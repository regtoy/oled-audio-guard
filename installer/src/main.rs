#![windows_subsystem = "windows"]

use std::ffi::c_void;
use std::fs;
use std::mem::{size_of, zeroed};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::thread;
use std::time::Duration;

use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::Foundation::{CloseHandle, COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect,
    SelectObject, SetBkColor, SetBkMode, SetTextColor, TextOutW, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC,
    HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
    HKEY_CURRENT_USER, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows_sys::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};
use windows_sys::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    DrawIconEx, GetMessageW, GetWindowLongPtrW, IsDialogMessageW, LoadCursorW, LoadImageW,
    MessageBoxW, MoveWindow, PostQuitMessage, RegisterClassW, SendMessageW, SetWindowLongPtrW,
    SetWindowTextW, ShowWindow, SystemParametersInfoW, TranslateMessage, BM_GETCHECK, BM_SETCHECK,
    BS_AUTOCHECKBOX, BS_AUTORADIOBUTTON, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, DI_NORMAL, GWLP_USERDATA,
    HICON, IDC_ARROW, IDYES, IMAGE_ICON, LR_DEFAULTSIZE, MB_ICONERROR, MB_ICONINFORMATION,
    MB_ICONQUESTION, MB_OK, MB_YESNO, MSG, SPI_GETWORKAREA, SW_SHOWNORMAL, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLORSTATIC, WM_DESTROY, WM_PAINT, WM_SETFONT, WNDCLASSW, WS_CAPTION, WS_CHILD,
    WS_GROUP, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

const APP_PAYLOAD: &[u8] = include_bytes!("../../target/release/OLEDAudioGuard.exe");

const APP_DIR_NAME: &str = "OLED Audio Guard";
const APP_EXE_NAME: &str = "OLEDAudioGuard.exe";
const UNINSTALL_EXE_NAME: &str = "Uninstall.exe";
const SHORTCUT_NAME: &str = "OLED Audio Guard.lnk";
const UNINSTALL_REG_KEY: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\OLEDAudioGuard";
const LEGACY_UNINSTALL_KEY: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\SamsungOLEDAudioGuard";
const RUN_REG_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
const IID_ISHELL_LINK_W: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
const IID_IPERSIST_FILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);

const ID_RADIO_TR: usize = 3001;
const ID_RADIO_EN: usize = 3002;
const ID_CHK_STARTUP: usize = 3003;
const ID_CHK_DESKTOP: usize = 3004;
const ID_CHK_LAUNCH: usize = 3005;
const ID_BTN_INSTALL: usize = 3006;
const ID_BTN_CANCEL: usize = 3007;

const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lang {
    Tr,
    En,
}

impl Lang {
    fn detect() -> Self {
        unsafe {
            if (GetUserDefaultUILanguage() & 0x03FF) == 0x001F {
                Self::Tr
            } else {
                Self::En
            }
        }
    }
}

struct Strs {
    win_title: &'static str,
    header_sub: &'static str,
    install_to: &'static str,
    lang_lbl: &'static str,
    opt_startup: &'static str,
    opt_desktop: &'static str,
    opt_launch: &'static str,
    btn_install: &'static str,
    btn_installing: &'static str,
    btn_cancel: &'static str,
    done_msg: &'static str,
    err_prefix: &'static str,
    uninst_confirm: &'static str,
    uninst_done: &'static str,
}

const TR: Strs = Strs {
    win_title: "OLED Audio Guard v5.3 beta — Kurulum",
    header_sub: "Çoklu Ekran Sadece Ses Modu ve Akıllı OLED Koruma",
    install_to: "Kurulum Klasörü",
    lang_lbl: "Kurulum Dili",
    opt_startup: "Windows ile başlat",
    opt_desktop: "Masaüstü kısayolu oluştur",
    opt_launch: "Kurulumdan sonra Kurulum Sihirbazını aç",
    btn_install: "Kur",
    btn_installing: "Kuruluyor...",
    btn_cancel: "İptal",
    done_msg: "Kurulum tamamlandı.",
    err_prefix: "Kurulum hatası: ",
    uninst_confirm: "OLED Audio Guard sistemden kaldırılsın mı?",
    uninst_done: "OLED Audio Guard başarıyla kaldırıldı.",
};

const EN: Strs = Strs {
    win_title: "OLED Audio Guard v5.3 beta — Setup",
    header_sub: "Multi-Monitor Audio-Only & Smart OLED Protection",
    install_to: "Install Location",
    lang_lbl: "Language",
    opt_startup: "Start with Windows",
    opt_desktop: "Create Desktop shortcut",
    opt_launch: "Launch Setup Wizard after install",
    btn_install: "Install",
    btn_installing: "Installing...",
    btn_cancel: "Cancel",
    done_msg: "Installation complete.",
    err_prefix: "Installation error: ",
    uninst_confirm: "Remove OLED Audio Guard from this PC?",
    uninst_done: "OLED Audio Guard has been uninstalled.",
};

fn strs(l: Lang) -> &'static Strs {
    match l {
        Lang::Tr => &TR,
        Lang::En => &EN,
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[inline]
fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

fn install_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join("Programs").join(APP_DIR_NAME)
}

fn start_menu_programs() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base)
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
}

fn start_menu_lnk() -> PathBuf {
    start_menu_programs().join(SHORTCUT_NAME)
}

fn desktop_lnk() -> PathBuf {
    let base = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join("Desktop").join(SHORTCUT_NAME)
}

fn signal_quit_events() {
    for ev in [
        "Local\\OLEDAudioGuard_Quit",
        "Local\\SamsungOLEDAudioGuard_Quit",
        "Local\\G80SDAudioMode_Quit",
    ] {
        unsafe {
            let w = to_wide(ev);
            let h = OpenEventW(EVENT_MODIFY_STATE, 0, w.as_ptr());
            if !h.is_null() {
                SetEvent(h);
                CloseHandle(h);
            }
        }
    }
    thread::sleep(Duration::from_millis(600));
}

fn cleanup_legacy_v50() {
    // Clean up v5.0 Samsung-specific install dir, shortcut, and uninstall entry cleanly during upgrade
    let _ = fs::remove_file(start_menu_programs().join("Samsung OLED Audio Guard.lnk"));
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let old_dir = PathBuf::from(local)
            .join("Programs")
            .join("Samsung OLED Audio Guard");
        if old_dir.is_dir() {
            let _ = fs::remove_dir_all(&old_dir);
        }
    }
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, to_wide(LEGACY_UNINSTALL_KEY).as_ptr());
    }
}

#[repr(C)]
struct IUnknownVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IShellLinkWVtbl {
    base: IUnknownVtbl,
    get_path: *const c_void,
    get_id_list: *const c_void,
    set_id_list: *const c_void,
    get_description: *const c_void,
    set_description: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    get_working_dir: *const c_void,
    set_working_dir: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    get_arguments: *const c_void,
    set_arguments: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    get_hotkey: *const c_void,
    set_hotkey: *const c_void,
    get_show_cmd: *const c_void,
    set_show_cmd: *const c_void,
    get_icon_location: *const c_void,
    set_icon_location: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> HRESULT,
    set_relative_path: *const c_void,
    resolve: *const c_void,
    set_path: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
}

#[repr(C)]
struct IPersistFileVtbl {
    base: IUnknownVtbl,
    get_class_id: *const c_void,
    is_dirty: *const c_void,
    load: *const c_void,
    save: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> HRESULT,
}

struct ComPtr(*mut c_void);
impl Drop for ComPtr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let vtbl = *(self.0 as *const *const IUnknownVtbl);
                ((*vtbl).release)(self.0);
            }
        }
    }
}

fn create_shortcut(lnk_path: &Path, target_exe: &Path, work_dir: &Path, desc: &str) -> bool {
    if let Some(parent) = lnk_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    unsafe {
        let co_hr = CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
        let must_uninit = co_hr == 0 || co_hr == 1;
        let ok = (|| -> bool {
            let mut sl_raw: *mut c_void = null_mut();
            if CoCreateInstance(
                &CLSID_SHELL_LINK,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_ISHELL_LINK_W,
                &mut sl_raw,
            ) != 0
                || sl_raw.is_null()
            {
                return false;
            }
            let sl = ComPtr(sl_raw);
            let sl_vtbl = *(sl.0 as *const *const IShellLinkWVtbl);

            let exe_w = to_wide(&target_exe.to_string_lossy());
            let dir_w = to_wide(&work_dir.to_string_lossy());
            let desc_w = to_wide(desc);
            ((*sl_vtbl).set_path)(sl.0, exe_w.as_ptr());
            ((*sl_vtbl).set_working_dir)(sl.0, dir_w.as_ptr());
            ((*sl_vtbl).set_description)(sl.0, desc_w.as_ptr());
            ((*sl_vtbl).set_icon_location)(sl.0, exe_w.as_ptr(), 0);

            let mut pf_raw: *mut c_void = null_mut();
            if ((*sl_vtbl).base.query_interface)(sl.0, &IID_IPERSIST_FILE, &mut pf_raw) != 0
                || pf_raw.is_null()
            {
                return false;
            }
            let pf = ComPtr(pf_raw);
            let pf_vtbl = *(pf.0 as *const *const IPersistFileVtbl);
            let lnk_w = to_wide(&lnk_path.to_string_lossy());
            ((*pf_vtbl).save)(pf.0, lnk_w.as_ptr(), 1) == 0
        })();
        if must_uninit {
            CoUninitialize();
        }
        ok
    }
}

unsafe fn reg_set_sz(hkey: windows_sys::Win32::System::Registry::HKEY, name: &str, val: &str) {
    let n = to_wide(name);
    let v = to_wide(val);
    RegSetValueExW(
        hkey,
        n.as_ptr(),
        0,
        REG_SZ,
        v.as_ptr() as *const u8,
        (v.len() * 2) as u32,
    );
}

unsafe fn reg_set_dword(hkey: windows_sys::Win32::System::Registry::HKEY, name: &str, val: u32) {
    let n = to_wide(name);
    RegSetValueExW(
        hkey,
        n.as_ptr(),
        0,
        REG_DWORD,
        &val as *const u32 as *const u8,
        size_of::<u32>() as u32,
    );
}

fn write_uninstall_entry(dir: &Path, exe: &Path, uninst_exe: &Path) {
    unsafe {
        let key_w = to_wide(UNINSTALL_REG_KEY);
        let mut hkey = null_mut();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            key_w.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            null(),
            &mut hkey,
            null_mut(),
        ) == 0
        {
            reg_set_sz(hkey, "DisplayName", "OLED Audio Guard");
            reg_set_sz(hkey, "DisplayVersion", "5.3.0-beta.1");
            reg_set_sz(hkey, "Publisher", "OLED Audio Guard");
            reg_set_sz(hkey, "InstallLocation", &dir.to_string_lossy());
            reg_set_sz(hkey, "DisplayIcon", &format!("{},0", exe.to_string_lossy()));
            reg_set_sz(
                hkey,
                "UninstallString",
                &format!("\"{}\" --uninstall", uninst_exe.to_string_lossy()),
            );
            let kb = ((APP_PAYLOAD.len() * 2) / 1024).max(512) as u32;
            reg_set_dword(hkey, "EstimatedSize", kb);
            reg_set_dword(hkey, "NoModify", 1);
            reg_set_dword(hkey, "NoRepair", 1);
            RegCloseKey(hkey);
        }
    }
}

fn configure_startup(exe: Option<&Path>) {
    unsafe {
        let key_w = to_wide(RUN_REG_KEY);
        let mut hkey = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, key_w.as_ptr(), 0, KEY_WRITE, &mut hkey) == 0 {
            let _ = RegDeleteValueW(hkey, to_wide("G80SDAudioMode").as_ptr());
            let _ = RegDeleteValueW(hkey, to_wide("SamsungOLEDAudioGuard").as_ptr());
            if let Some(p) = exe {
                reg_set_sz(
                    hkey,
                    "OLEDAudioGuard",
                    &format!("\"{}\"", p.to_string_lossy()),
                );
            } else {
                let _ = RegDeleteValueW(hkey, to_wide("OLEDAudioGuard").as_ptr());
            }
            RegCloseKey(hkey);
        }
    }
}

fn perform_install(
    lang: Lang,
    enable_startup: bool,
    desktop_shortcut: bool,
    launch_wizard: bool,
) -> Result<(), String> {
    signal_quit_events();
    cleanup_legacy_v50();

    let dir = install_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let target_exe = dir.join(APP_EXE_NAME);
    let mut last_err = None;
    for _ in 0..8 {
        match fs::write(&target_exe, APP_PAYLOAD) {
            Ok(()) => {
                last_err = None;
                break;
            }
            Err(e) => {
                last_err = Some(e.to_string());
                thread::sleep(Duration::from_millis(250));
            }
        }
    }
    if let Some(e) = last_err {
        return Err(e);
    }

    let uninst_exe = dir.join(UNINSTALL_EXE_NAME);
    if let Ok(cur) = std::env::current_exe() {
        if cur != uninst_exe {
            let _ = fs::copy(&cur, &uninst_exe);
        }
    }

    if let Ok(appdata) = std::env::var("APPDATA") {
        let cfg_dir = PathBuf::from(&appdata).join("OLEDAudioGuard");
        let _ = fs::create_dir_all(&cfg_dir);
        let ini = cfg_dir.join("settings.ini");
        if !ini.is_file() {
            // Migrate existing settings/tizen if present from earlier version before seeding default language
            for old in ["SamsungOLEDAudioGuard", "G80SDAudioMode"] {
                let old_dir = PathBuf::from(&appdata).join(old);
                for fname in ["tizen.json", "settings.ini"] {
                    let src = old_dir.join(fname);
                    let dst = cfg_dir.join(fname);
                    if src.is_file() && !dst.is_file() {
                        let _ = fs::copy(&src, &dst);
                    }
                }
            }
            if !ini.is_file() {
                let code = if lang == Lang::Tr { "tr" } else { "en" };
                let _ = fs::write(&ini, format!("Language={}\r\n", code));
            }
        }
    }

    let _ = create_shortcut(&start_menu_lnk(), &target_exe, &dir, "OLED Audio Guard");
    if desktop_shortcut {
        let _ = create_shortcut(&desktop_lnk(), &target_exe, &dir, "OLED Audio Guard");
    }

    write_uninstall_entry(&dir, &target_exe, &uninst_exe);
    configure_startup(if enable_startup { Some(&target_exe) } else { None });

    if launch_wizard {
        unsafe {
            let op = to_wide("open");
            let file = to_wide(&target_exe.to_string_lossy());
            let args = to_wide("--wizard");
            let wd = to_wide(&dir.to_string_lossy());
            ShellExecuteW(
                null_mut(),
                op.as_ptr(),
                file.as_ptr(),
                args.as_ptr(),
                wd.as_ptr(),
                SW_SHOWNORMAL,
            );
        }
    }
    Ok(())
}

fn perform_uninstall(lang: Lang, silent: bool) {
    let s = strs(lang);
    if !silent {
        let title = to_wide(s.win_title);
        let body = to_wide(s.uninst_confirm);
        let ans = unsafe {
            MessageBoxW(
                null_mut(),
                body.as_ptr(),
                title.as_ptr(),
                MB_YESNO | MB_ICONQUESTION,
            )
        };
        if ans != IDYES {
            return;
        }
    }

    signal_quit_events();
    configure_startup(None);
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, to_wide(UNINSTALL_REG_KEY).as_ptr());
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, to_wide(LEGACY_UNINSTALL_KEY).as_ptr());
    }
    let _ = fs::remove_file(start_menu_lnk());
    let _ = fs::remove_file(desktop_lnk());

    let dir = install_dir();
    let _ = fs::remove_file(dir.join(APP_EXE_NAME));

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let cmd_str = format!(
        "ping -n 2 127.0.0.1 >nul & rd /s /q \"{}\"",
        dir.to_string_lossy()
    );
    let _ = Command::new("cmd.exe")
        .args(["/C", &cmd_str])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();

    if !silent {
        unsafe {
            let title = to_wide(s.win_title);
            let body = to_wide(s.uninst_done);
            MessageBoxW(
                null_mut(),
                body.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }
}

struct SetupState {
    hwnd: HWND,
    dpi: i32,
    lang: Lang,
    font_title: HFONT,
    font_sub: HFONT,
    font_bold: HFONT,
    font_body: HFONT,
    brush_white: HBRUSH,
    brush_footer: HBRUSH,
    brush_line: HBRUSH,
    brush_accent: HBRUSH,
    app_icon: HICON,

    lbl_lang: HWND,
    lbl_path_hdr: HWND,
    chk_startup: HWND,
    chk_desktop: HWND,
    chk_launch: HWND,
    btn_install: HWND,
    btn_cancel: HWND,
}

impl SetupState {
    fn sc(&self, v: i32) -> i32 {
        (v * self.dpi + 48) / 96
    }
    fn set_text(h: HWND, t: &str) {
        unsafe {
            SetWindowTextW(h, to_wide(t).as_ptr());
        }
    }
    fn is_checked(h: HWND) -> bool {
        unsafe { SendMessageW(h, BM_GETCHECK, 0, 0) as usize == BST_CHECKED }
    }
    fn refresh_labels(&self) {
        let s = strs(self.lang);
        Self::set_text(self.hwnd, s.win_title);
        Self::set_text(self.lbl_lang, s.lang_lbl);
        Self::set_text(self.lbl_path_hdr, s.install_to);
        Self::set_text(self.chk_startup, s.opt_startup);
        Self::set_text(self.chk_desktop, s.opt_desktop);
        Self::set_text(self.chk_launch, s.opt_launch);
        Self::set_text(self.btn_install, s.btn_install);
        Self::set_text(self.btn_cancel, s.btn_cancel);
        unsafe {
            InvalidateRect(self.hwnd, null(), 1);
        }
    }
    fn paint(&self) {
        unsafe {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc: HDC = BeginPaint(self.hwnd, &mut ps);
            let cw = self.sc(500);
            let ch = self.sc(368);
            let hdr_h = self.sc(80);
            let ftr_y = self.sc(312);

            FillRect(hdc, &RECT { left: 0, top: 0, right: cw, bottom: ftr_y }, self.brush_white);
            FillRect(hdc, &RECT { left: 0, top: ftr_y, right: cw, bottom: ch }, self.brush_footer);
            FillRect(hdc, &RECT { left: 0, top: ftr_y, right: cw, bottom: ftr_y + 1 }, self.brush_line);
            FillRect(
                hdc,
                &RECT { left: 0, top: hdr_h - self.sc(3), right: cw, bottom: hdr_h },
                self.brush_accent,
            );

            if !self.app_icon.is_null() {
                let sz = self.sc(42);
                DrawIconEx(hdc, self.sc(22), self.sc(18), self.app_icon, sz, sz, 0, null_mut(), DI_NORMAL);
            }

            SetBkMode(hdc, TRANSPARENT as i32);
            let old = SelectObject(hdc, self.font_title as HGDIOBJ);
            SetTextColor(hdc, rgb(15, 23, 42));
            let t = to_wide("OLED Audio Guard v5.3 beta");
            TextOutW(hdc, self.sc(76), self.sc(17), t.as_ptr(), (t.len() - 1) as i32);

            SelectObject(hdc, self.font_sub as HGDIOBJ);
            SetTextColor(hdc, rgb(100, 116, 139));
            let sub = to_wide(strs(self.lang).header_sub);
            TextOutW(hdc, self.sc(76), self.sc(45), sub.as_ptr(), (sub.len() - 1) as i32);

            SelectObject(hdc, old);
            EndPaint(self.hwnd, &ps);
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

unsafe fn ctl(
    parent: HWND,
    cls: &str,
    txt: &str,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: usize,
    font: HFONT,
) -> HWND {
    let hinst = GetModuleHandleW(null());
    let hw = CreateWindowExW(
        0,
        to_wide(cls).as_ptr(),
        to_wide(txt).as_ptr(),
        WS_CHILD | WS_VISIBLE | style,
        x,
        y,
        w,
        h,
        parent,
        id as _,
        hinst,
        null(),
    );
    if !hw.is_null() {
        SendMessageW(hw, WM_SETFONT, font as WPARAM, 1);
    }
    hw
}

unsafe extern "system" fn setup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SetupState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_PAINT => {
            st.paint();
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            SetTextColor(hdc, rgb(30, 41, 59));
            SetBkColor(hdc, rgb(255, 255, 255));
            st.brush_white as LRESULT
        }
        WM_COMMAND => {
            match wparam & 0xFFFF {
                ID_RADIO_TR => {
                    st.lang = Lang::Tr;
                    st.refresh_labels();
                }
                ID_RADIO_EN => {
                    st.lang = Lang::En;
                    st.refresh_labels();
                }
                ID_BTN_CANCEL => {
                    DestroyWindow(hwnd);
                }
                ID_BTN_INSTALL => {
                    let s = strs(st.lang);
                    SetupState::set_text(st.btn_install, s.btn_installing);
                    EnableWindow(st.btn_install, 0);
                    EnableWindow(st.btn_cancel, 0);

                    let startup = SetupState::is_checked(st.chk_startup);
                    let desktop = SetupState::is_checked(st.chk_desktop);
                    let launch = SetupState::is_checked(st.chk_launch);

                    match perform_install(st.lang, startup, desktop, launch) {
                        Ok(()) => {
                            if !launch {
                                MessageBoxW(
                                    hwnd,
                                    to_wide(s.done_msg).as_ptr(),
                                    to_wide(s.win_title).as_ptr(),
                                    MB_OK | MB_ICONINFORMATION,
                                );
                            }
                            DestroyWindow(hwnd);
                        }
                        Err(err) => {
                            let msg_txt = format!("{}{}", s.err_prefix, err);
                            MessageBoxW(
                                hwnd,
                                to_wide(&msg_txt).as_ptr(),
                                to_wide(s.win_title).as_ptr(),
                                MB_OK | MB_ICONERROR,
                            );
                            SetupState::set_text(st.btn_install, s.btn_install);
                            EnableWindow(st.btn_install, 1);
                            EnableWindow(st.btn_cancel, 1);
                        }
                    }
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
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).map(|a| a.to_ascii_lowercase()).collect();
    let silent = args.iter().any(|a| a == "--silent" || a == "/s");
    let uninstall = args.iter().any(|a| a == "--uninstall" || a == "/u");
    let lang = Lang::detect();

    if uninstall {
        perform_uninstall(lang, silent);
        return;
    }
    if silent {
        let _ = perform_install(lang, true, false, false);
        return;
    }

    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES,
        };
        InitCommonControlsEx(&icc);

        let hinst = GetModuleHandleW(null());
        let app_icon = LoadImageW(hinst, 1 as *const u16, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE) as HICON;
        let cls_w = to_wide("OLEDAudioGuard_Setup_v5");
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(setup_wnd_proc);
        wc.hInstance = hinst;
        wc.hIcon = app_icon;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.lpszClassName = cls_w.as_ptr();
        RegisterClassW(&wc);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
        let hwnd = CreateWindowExW(
            0,
            cls_w.as_ptr(),
            to_wide(strs(lang).win_title).as_ptr(),
            style,
            0,
            0,
            500,
            368,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        if hwnd.is_null() {
            return;
        }

        let dpi = (GetDpiForWindow(hwnd) as i32).max(96);
        let sc = |v: i32| (v * dpi + 48) / 96;

        let mut wr = RECT { left: 0, top: 0, right: sc(500), bottom: sc(368) };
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

        let font_title = make_font(dpi, 14, true);
        let font_sub = make_font(dpi, 9, false);
        let font_bold = make_font(dpi, 9, true);
        let font_body = make_font(dpi, 9, false);

        let lbl_lang = ctl(hwnd, "STATIC", "", 0, sc(24), sc(98), sc(140), sc(20), 0, font_bold);
        let radio_tr = ctl(
            hwnd, "BUTTON", "Türkçe", WS_GROUP | WS_TABSTOP | BS_AUTORADIOBUTTON as u32,
            sc(170), sc(96), sc(95), sc(22), ID_RADIO_TR, font_body,
        );
        let radio_en = ctl(
            hwnd, "BUTTON", "English", WS_TABSTOP | BS_AUTORADIOBUTTON as u32,
            sc(275), sc(96), sc(95), sc(22), ID_RADIO_EN, font_body,
        );

        let lbl_path_hdr = ctl(hwnd, "STATIC", "", 0, sc(24), sc(136), sc(450), sc(20), 0, font_bold);
        let dir_str = install_dir().to_string_lossy().to_string();
        let _lbl_path_val = ctl(hwnd, "STATIC", &dir_str, 0, sc(24), sc(158), sc(452), sc(22), 0, font_sub);

        let chk_startup = ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            sc(24), sc(198), sc(440), sc(24), ID_CHK_STARTUP, font_body,
        );
        let chk_desktop = ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            sc(24), sc(228), sc(440), sc(24), ID_CHK_DESKTOP, font_body,
        );
        let chk_launch = ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            sc(24), sc(258), sc(440), sc(24), ID_CHK_LAUNCH, font_body,
        );

        let fy = sc(325);
        let bh = sc(30);
        let btn_cancel = ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_PUSHBUTTON as u32,
            sc(24), fy, sc(92), bh, ID_BTN_CANCEL, font_body,
        );
        let btn_install = ctl(
            hwnd, "BUTTON", "", WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            sc(368), fy, sc(108), bh, ID_BTN_INSTALL, font_bold,
        );

        SendMessageW(radio_tr, BM_SETCHECK, if lang == Lang::Tr { BST_CHECKED } else { BST_UNCHECKED }, 0);
        SendMessageW(radio_en, BM_SETCHECK, if lang == Lang::En { BST_CHECKED } else { BST_UNCHECKED }, 0);
        SendMessageW(chk_startup, BM_SETCHECK, BST_CHECKED, 0);
        SendMessageW(chk_desktop, BM_SETCHECK, BST_UNCHECKED, 0);
        SendMessageW(chk_launch, BM_SETCHECK, BST_CHECKED, 0);

        let st = Box::new(SetupState {
            hwnd,
            dpi,
            lang,
            font_title,
            font_sub,
            font_bold,
            font_body,
            brush_white: CreateSolidBrush(rgb(255, 255, 255)),
            brush_footer: CreateSolidBrush(rgb(241, 245, 249)),
            brush_line: CreateSolidBrush(rgb(226, 232, 240)),
            brush_accent: CreateSolidBrush(rgb(14, 114, 237)),
            app_icon,
            lbl_lang,
            lbl_path_hdr,
            chk_startup,
            chk_desktop,
            chk_launch,
            btn_install,
            btn_cancel,
        });
        st.refresh_labels();
        let raw = Box::into_raw(st);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);

        ShowWindow(hwnd, SW_SHOWNORMAL);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(hwnd, &msg) != 0 {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
