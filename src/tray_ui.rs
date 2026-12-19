use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE,
};
use windows_sys::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos, GetForegroundWindow, GetMessageW,
    GetWindowLongPtrW, GetWindowRect, IsDialogMessageW, IsWindow, KillTimer, MessageBoxW,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetCursorPos,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, TrackPopupMenuEx, TranslateMessage,
    GWLP_USERDATA, HICON, MB_ICONINFORMATION, MB_OK, MF_CHECKED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_APP, WM_COMMAND, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_ENDSESSION, WM_HOTKEY, WM_LBUTTONDBLCLK, WM_RBUTTONUP, WM_TIMER,
    WNDCLASSW,
};

use crate::audio;
use crate::blackout::BlackoutWindow;
use crate::config::{
    is_startup_enabled, set_startup_enabled, to_wide, write_state_atomic, AppSettings, PanelMethod,
    TizenConfig, WebOsConfig,
};
use crate::display::{
    get_active_displays, has_fullscreen_window_on, is_os_display_required, os_idle_seconds,
    resolve_topology, set_refresh_rate, Bounds, DisplayInfo, DisplayTopology,
};
use crate::hotkey::{self, HotkeySpec, DEFAULT_HOTKEY_MODS, FALLBACK_HOTKEY_VK};
use crate::i18n::{tr, Lang};
use crate::icon;
use crate::identify;
use crate::motion::MotionDetector;
use crate::mouse_lock;
use crate::tizen;
use crate::webos;use crate::window_mgr::WindowRescuer;
use crate::wizard;

const HOTKEY_ID: i32 = 0x5150;
const TIMER_GUARD_ID: usize = 1;

const WM_TRAYICON: u32 = WM_APP + 1;
const WM_APP_IPC: u32 = WM_APP + 2;
const WM_APP_TIZEN_DONE: u32 = WM_APP + 3;
const WM_APP_AUTO_SLEEP: u32 = WM_APP + 4;
const WM_APP_AUTO_WAKE: u32 = WM_APP + 5;
const WM_APP_REMOTE_WOKE: u32 = WM_APP + 6;
const WM_APP_STATUS_READY: u32 = WM_APP + 7;
const WM_APP_WIZARD_APPLIED: u32 = WM_APP + 8;
const WM_APP_WIZARD_CLOSED: u32 = WM_APP + 9;
const WM_APP_HOTKEY_SAVED: u32 = WM_APP + 10;
const WM_APP_HOTKEY_CLOSED: u32 = WM_APP + 11;

// IPC command codes
pub const IPC_TOGGLE: usize = 1;
pub const IPC_AUDIO_ONLY: usize = 2;
pub const IPC_DISPLAY_ON: usize = 3;
pub const IPC_WIZARD: usize = 4;
pub const IPC_IDENTIFY: usize = 5;
pub const IPC_HOTKEY: usize = 6;
pub const IPC_TEST_IDLE_6S: usize = 7;
pub const IPC_REFRESH_STATE: usize = 8;
pub const IPC_QUIT: usize = 9;

// Native menu command IDs
const CMD_TOGGLE: usize = 1001;
const CMD_METHOD_TIZEN: usize = 1002;
const CMD_METHOD_BLACKOUT: usize = 1003;
const CMD_LOCK_CURSOR: usize = 1004;
const CMD_RESCUE_WINDOWS: usize = 1005;
const CMD_ECO_60HZ: usize = 1006;
const CMD_INDEP_OLED: usize = 1007;
const CMD_AUTO_WAKE: usize = 1008;
const CMD_STATUS: usize = 1009;
const CMD_WIZARD: usize = 1010;
const CMD_STARTUP: usize = 1011;
const CMD_LANG_TR: usize = 1012;
const CMD_LANG_EN: usize = 1013;
const CMD_IDENTIFY: usize = 1014;
const CMD_SAFE_AUTO: usize = 1015;
pub const CMD_HOTKEY_CFG: usize = 1016;
const CMD_EXIT: usize = 1017;
const CMD_METHOD_WEBOS: usize = 1018;
const CMD_IDLE_BASE: usize = 1100;       // + minutes (0..240)
const CMD_TARGET_DISP_BASE: usize = 1500; // + display index (0..31)
const CMD_SAFE_DISP_BASE: usize = 1600;   // + display index (0..31)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SleepSource {
    None = 0,
    Manual = 1,
    AutoPcIdle = 2,
    AutoOledPassive = 3,
}

impl SleepSource {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Manual,
            2 => Self::AutoPcIdle,
            3 => Self::AutoOledPassive,
            _ => Self::None,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Manual => "Manual",
            Self::AutoPcIdle => "AutoPcIdle",
            Self::AutoOledPassive => "AutoOledPassive",
        }
    }
}

struct SharedMonitorState {
    running: AtomicBool,
    sleep_source: AtomicU8,
    sleep_session_id: AtomicUsize,
    wake_check_in_flight: AtomicBool,
    used_tizen: AtomicBool,
    used_webos: AtomicBool,
    lang_code: AtomicU8,
    auto_idle_sec: AtomicU32,
    test_idle_override_sec: AtomicU32,
    indep_oled_idle: AtomicBool,
    auto_wake: AtomicBool,
    target_x: AtomicI32,
    target_y: AtomicI32,
    target_w: AtomicI32,
    target_h: AtomicI32,
    slept_at: Mutex<Instant>,
    reset_activity_flag: AtomicBool,
    telemetry: Mutex<TelemetrySnapshot>,
}

#[derive(Clone, Default)]
struct TelemetrySnapshot {
    passive_sec: f64,
    target_sec: u32,
    os_display_required: bool,
    motion_pct: f64,
    sample_ms: u64,
    last_reason: String,
    last_tizen_cmd: String,
    cached_audio_status: String,
    target_display_name: String,
    status_dialog_text: Option<String>,
    failed_sleep_session_id: usize,
}

impl SharedMonitorState {
    fn lang(&self) -> Lang {
        if self.lang_code.load(Ordering::Relaxed) == 0 {
            Lang::Tr
        } else {
            Lang::En
        }
    }
    fn set_lang(&self, l: Lang) {
        self.lang_code
            .store(if l == Lang::Tr { 0 } else { 1 }, Ordering::Relaxed);
    }
    fn target_bounds(&self) -> Bounds {
        Bounds {
            x: self.target_x.load(Ordering::Relaxed),
            y: self.target_y.load(Ordering::Relaxed),
            w: self.target_w.load(Ordering::Relaxed),
            h: self.target_h.load(Ordering::Relaxed),
        }
    }
    fn set_target_bounds(&self, b: Bounds) {
        self.target_x.store(b.x, Ordering::Relaxed);
        self.target_y.store(b.y, Ordering::Relaxed);
        self.target_w.store(b.w, Ordering::Relaxed);
        self.target_h.store(b.h, Ordering::Relaxed);
    }
}

enum TizenJob {
    SendPictureOff(TizenConfig, usize),
    SendExit(TizenConfig),
    CheckRemoteWake(TizenConfig, usize),
    WebOsOff(WebOsConfig, usize),
    WebOsOn(WebOsConfig),
    WebOsCheckWake(WebOsConfig, usize),
    FetchStatusDialog(TizenConfig, WebOsConfig, PanelMethod, String, String, Lang),
}

struct AppController {
    hwnd: HWND,
    wizard_hwnd: HWND,
    hotkey_dlg_hwnd: HWND,
    taskbar_created_msg: u32,
    settings: AppSettings,
    tizen_cfg: TizenConfig,
    webos_cfg: WebOsConfig,
    topology: Option<DisplayTopology>,
    /// Snapshot of connected displays at the moment the tray context menu opened (for index dispatch).
    menu_displays: Vec<DisplayInfo>,
    saved_refresh_rate: u32,
    sleep_source: SleepSource,
    sleep_session_id: usize,
    used_tizen: bool,
    used_webos: bool,
    hotkey_ok: bool,
    active_hotkey: HotkeySpec,
    tray_icon_px: i32,
    icon_on: HICON,
    icon_sleep: HICON,
    blackout: Option<BlackoutWindow>,
    rescuer: WindowRescuer,
    shared: Arc<SharedMonitorState>,
    tizen_tx: Sender<TizenJob>,
    shutdown_event: HANDLE,
    cold_start_ms: u64,
}

fn current_taskbar_dpi() -> u32 {
    unsafe {
        let tray = FindWindowW(to_wide("Shell_TrayWnd").as_ptr(), null());
        let dpi = if !tray.is_null() {
            GetDpiForWindow(tray)
        } else {
            GetDpiForSystem()
        };
        if dpi >= 96 { dpi } else { 96 }
    }
}

impl AppController {
    fn rebuild_tray_icons_if_needed(&mut self) {
        let px = icon::tray_icon_pixel_size(current_taskbar_dpi());
        if px == self.tray_icon_px && !self.icon_on.is_null() && !self.icon_sleep.is_null() {
            return;
        }
        unsafe {
            if !self.icon_on.is_null() {
                DestroyIcon(self.icon_on);
            }
            if !self.icon_sleep.is_null() {
                DestroyIcon(self.icon_sleep);
            }
        }
        self.tray_icon_px = px;
        self.icon_on = icon::create_hicon(px, false);
        self.icon_sleep = icon::create_hicon(px, true);
    }

    fn refresh_displays(&mut self) -> bool {
        if let Some(topo) = resolve_topology(
            &self.settings.target_display_id,
            &self.settings.safe_display_id,
        ) {
            self.shared.set_target_bounds(topo.target.bounds);
            let allowed_bounds: Vec<Bounds> = topo.allowed_others.iter().map(|d| d.bounds).collect();
            mouse_lock::update_topology(topo.target.bounds, &allowed_bounds);
            if let Ok(mut tel) = self.shared.telemetry.lock() {
                tel.target_display_name = topo.target.friendly_name.clone();
            }
            self.topology = Some(topo);
            true
        } else {
            self.topology = None;
            false
        }
    }

    fn sync_shared_settings(&self) {
        self.shared.set_lang(self.settings.language);
        self.shared
            .auto_idle_sec
            .store(self.settings.auto_idle_minutes * 60, Ordering::Relaxed);
        self.shared
            .indep_oled_idle
            .store(self.settings.independent_oled_idle, Ordering::Relaxed);
        self.shared
            .auto_wake
            .store(self.settings.auto_wake_on_activity, Ordering::Relaxed);
    }

    fn current_hotkey_label(&self) -> String {
        self.active_hotkey.format_label(self.settings.language)
    }

    fn register_configured_hotkey(&mut self) {
        unsafe {
            UnregisterHotKey(self.hwnd, HOTKEY_ID);
        }
        let spec = self.settings.hotkey_spec();
        if !spec.is_enabled() {
            self.active_hotkey = spec;
            self.hotkey_ok = true;
            return;
        }
        unsafe {
            if RegisterHotKey(self.hwnd, HOTKEY_ID, spec.mods | MOD_NOREPEAT, spec.vk) != 0 {
                self.active_hotkey = spec;
                self.hotkey_ok = true;
                return;
            }
            // Only auto-fallback to Ctrl+Alt+F12 when the user is still on untouched default Ctrl+Alt+G
            if spec.is_default()
                && RegisterHotKey(
                    self.hwnd,
                    HOTKEY_ID,
                    DEFAULT_HOTKEY_MODS | MOD_NOREPEAT,
                    FALLBACK_HOTKEY_VK,
                ) != 0
            {
                self.active_hotkey = HotkeySpec {
                    mods: DEFAULT_HOTKEY_MODS,
                    vk: FALLBACK_HOTKEY_VK,
                };
                self.hotkey_ok = true;
                return;
            }
        }
        self.active_hotkey = spec;
        self.hotkey_ok = false;
    }

    fn open_or_focus_hotkey_dlg(&mut self) {
        unsafe {
            if !self.hotkey_dlg_hwnd.is_null() && IsWindow(self.hotkey_dlg_hwnd) != 0 {
                SetForegroundWindow(self.hotkey_dlg_hwnd);
                return;
            }
        }
        self.hotkey_dlg_hwnd = hotkey::open_hotkey_dialog(
            self.hwnd,
            HOTKEY_ID,
            self.settings.hotkey_spec(),
            self.settings.language,
            WM_APP_HOTKEY_SAVED,
            WM_APP_HOTKEY_CLOSED,
        );
    }

    fn add_or_update_tray(&self, add: bool) {
        let s = tr(self.settings.language);
        let disp_short = self
            .topology
            .as_ref()
            .map(|t| t.target.display_name())
            .unwrap_or("Display");
        let hk_lbl = self.current_hotkey_label();
        unsafe {
            let mut nid: NOTIFYICONDATAW = zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = 1;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_TRAYICON;
            nid.hIcon = if self.sleep_source != SleepSource::None {
                self.icon_sleep
            } else {
                self.icon_on
            };
            let tip = match self.sleep_source {
                SleepSource::Manual => {
                    if self.active_hotkey.is_enabled() {
                        format!("{} ({}) — {}", disp_short, s.tip_audio_only, hk_lbl)
                    } else {
                        format!("{} ({})", disp_short, s.tip_audio_only)
                    }
                }
                SleepSource::AutoPcIdle | SleepSource::AutoOledPassive => {
                    format!("{} — {}", disp_short, s.tip_oled_sleep)
                }
                SleepSource::None => {
                    if self.settings.auto_idle_minutes > 0 {
                        format!(
                            "{} — {} ({} {})",
                            disp_short,
                            s.tip_active,
                            self.settings.auto_idle_minutes,
                            s.menu_minutes_suffix
                        )
                    } else {
                        format!("{} — {}", disp_short, s.tip_auto_off)
                    }
                }
            };
            let tip_w = to_wide(&tip);
            let copy_len = tip_w.len().min(nid.szTip.len() - 1);
            nid.szTip[..copy_len].copy_from_slice(&tip_w[..copy_len]);
            Shell_NotifyIconW(if add { NIM_ADD } else { NIM_MODIFY }, &nid);
        }
    }

    fn remove_tray(&self) {
        unsafe {
            let mut nid: NOTIFYICONDATAW = zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = 1;
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }

    fn open_or_focus_wizard(&mut self) {
        unsafe {
            if !self.wizard_hwnd.is_null() && IsWindow(self.wizard_hwnd) != 0 {
                SetForegroundWindow(self.wizard_hwnd);
                return;
            }
        }
        self.tizen_cfg = TizenConfig::load();
        self.webos_cfg = WebOsConfig::load();
        self.wizard_hwnd = wizard::open_wizard(
            self.hwnd,
            self.settings.clone(),
            self.tizen_cfg.clone(),
            self.webos_cfg.clone(),
            WM_APP_WIZARD_APPLIED,
            WM_APP_WIZARD_CLOSED,
        );
    }

    fn on_wizard_applied(&mut self) {
        // Restore any currently sleeping display cleanly before applying potentially new target display
        if self.sleep_source != SleepSource::None {
            self.restore_all(true);
        }
        self.settings = AppSettings::load();
        self.tizen_cfg = TizenConfig::load();
        self.webos_cfg = WebOsConfig::load();
        self.refresh_displays();
        self.sync_shared_settings();
        self.shared
            .reset_activity_flag
            .store(true, Ordering::SeqCst);
        self.add_or_update_tray(false);
        self.write_state_snapshot();
    }

    fn enter_sleep(&mut self, source: SleepSource) {
        if self.sleep_source != SleepSource::None {
            return;
        }
        if !self.refresh_displays() {
            return;
        }
        let topo = self.topology.clone().unwrap();
        let target = topo.target;
        let safe_opt = topo.safe_rescue;
        let allowed_bounds: Vec<Bounds> = topo.allowed_others.iter().map(|d| d.bounds).collect();
        let is_manual = source == SleepSource::Manual;

        self.tizen_cfg = TizenConfig::load();
        self.webos_cfg = WebOsConfig::load();

        if let Some(ref safe) = safe_opt {
            if is_manual && self.settings.rescue_windows {
                let bo_hwnd = self
                    .blackout
                    .as_ref()
                    .map(|b| b.hwnd())
                    .unwrap_or(null_mut());
                self.rescuer
                    .rescue_from_display(target.bounds, safe.bounds, self.hwnd, bo_hwnd, true);
            }
        }

        if self.settings.eco_60hz && target.refresh_rate > 60 {
            self.saved_refresh_rate = target.refresh_rate;
            set_refresh_rate(&target.gdi_name, 60);
            self.refresh_displays();
        } else {
            self.saved_refresh_rate = 0;
        }

        // Multi-monitor cursor handling: move off sleeping screen onto safe display & allow free travel across ALL other active displays!
        if is_manual && !allowed_bounds.is_empty() {
            if let Some(ref safe) = safe_opt {
                unsafe {
                    let mut pt: POINT = zeroed();
                    if GetCursorPos(&mut pt) != 0 && target.bounds.contains(pt.x, pt.y) {
                        SetCursorPos(
                            safe.bounds.x + safe.bounds.w / 2,
                            safe.bounds.y + safe.bounds.h / 2,
                        );
                    }
                }
            }
            if self.settings.lock_cursor {
                mouse_lock::install(target.bounds, &allowed_bounds);
            }
        }

        self.sleep_session_id = self.sleep_session_id.wrapping_add(1).max(1);
        let sid = self.sleep_session_id;
        self.shared.sleep_session_id.store(sid, Ordering::SeqCst);

        self.used_tizen = false;
        self.used_webos = false;
        if self.settings.panel_method == PanelMethod::Tizen && self.tizen_cfg.is_configured() {
            self.used_tizen = true;
            let _ = self
                .tizen_tx
                .send(TizenJob::SendPictureOff(self.tizen_cfg.clone(), sid));
        } else if self.settings.panel_method == PanelMethod::WebOs && self.webos_cfg.is_configured()
        {
            self.used_webos = true;
            let _ = self
                .tizen_tx
                .send(TizenJob::WebOsOff(self.webos_cfg.clone(), sid));
        } else {
            // Blackout selected OR selected hardware method is not paired yet -> always cover display
            if let Some(ref mut bo) = self.blackout {
                bo.show_cover(target.bounds);
            }
        }

        self.sleep_source = source;
        self.shared
            .sleep_source
            .store(source as u8, Ordering::SeqCst);
        self.shared
            .used_tizen
            .store(self.used_tizen, Ordering::SeqCst);
        self.shared
            .used_webos
            .store(self.used_webos, Ordering::SeqCst);
        self.shared
            .test_idle_override_sec
            .store(0, Ordering::SeqCst);
        if let Ok(mut ts) = self.shared.slept_at.lock() {
            *ts = Instant::now();
        }

        unsafe {
            SetTimer(self.hwnd, TIMER_GUARD_ID, 1500, None);
        }
        self.add_or_update_tray(false);
        self.write_state_snapshot();
    }

    fn restore_all(&mut self, send_tizen_wake: bool) {
        // 1. ALWAYS unlock cursor FIRST (0 ms latency, impossible to get stuck)
        mouse_lock::uninstall();
        unsafe {
            KillTimer(self.hwnd, TIMER_GUARD_ID);
        }

        let was_sleeping = self.sleep_source != SleepSource::None;
        let need_wake = send_tizen_wake && self.used_tizen && self.tizen_cfg.is_configured();
        let need_webos_wake = send_tizen_wake && self.used_webos && self.webos_cfg.is_configured();

        self.used_tizen = false;
        self.used_webos = false;
        self.sleep_source = SleepSource::None;
        self.shared.sleep_source.store(0, Ordering::SeqCst);
        self.shared.sleep_session_id.store(0, Ordering::SeqCst);
        self.shared.used_tizen.store(false, Ordering::SeqCst);
        self.shared.used_webos.store(false, Ordering::SeqCst);
        self.shared
            .test_idle_override_sec
            .store(0, Ordering::SeqCst);
        self.shared
            .reset_activity_flag
            .store(true, Ordering::SeqCst);

        if let Some(ref mut bo) = self.blackout {
            bo.hide();
        }

        if self.saved_refresh_rate > 0 {
            if let Some(ref topo) = self.topology {
                set_refresh_rate(&topo.target.gdi_name, self.saved_refresh_rate);
            }
            self.saved_refresh_rate = 0;
        }

        self.rescuer.restore_all();

        if need_wake {
            let _ = self
                .tizen_tx
                .send(TizenJob::SendExit(self.tizen_cfg.clone()));
        }
        if need_webos_wake {
            let _ = self.tizen_tx.send(TizenJob::WebOsOn(self.webos_cfg.clone()));
        }

        if was_sleeping {
            let s = tr(self.settings.language);
            if let Ok(mut tel) = self.shared.telemetry.lock() {
                tel.last_reason = if send_tizen_wake {
                    s.rsn_woke_user.to_string()
                } else {
                    s.rsn_woke_remote.to_string()
                };
            }
        }

        self.add_or_update_tray(false);
        self.write_state_snapshot();
    }

    fn toggle_manual(&mut self) {
        if self.sleep_source != SleepSource::None {
            self.restore_all(true);
        } else {
            self.enter_sleep(SleepSource::Manual);
        }
    }

    fn on_guard_timer(&mut self) {
        if self.sleep_source == SleepSource::None {
            return;
        }
        if let Some(ref topo) = self.topology {
            if self.sleep_source == SleepSource::Manual && self.settings.rescue_windows {
                if let Some(ref safe) = topo.safe_rescue {
                    let bo_hwnd = self
                        .blackout
                        .as_ref()
                        .map(|b| b.hwnd())
                        .unwrap_or(null_mut());
                    self.rescuer.rescue_from_display(
                        topo.target.bounds,
                        safe.bounds,
                        self.hwnd,
                        bo_hwnd,
                        false,
                    );
                }
            }
            if let Some(ref bo) = self.blackout {
                if bo.is_visible() {
                    bo.keep_on_top(topo.target.bounds);
                }
            }
        }
    }

    fn on_tizen_done(&mut self, sid: usize) {
        let mut fallback_needed = false;
        if sid != 0 && sid == self.sleep_session_id {
            if let Ok(mut tel) = self.shared.telemetry.lock() {
                if tel.failed_sleep_session_id == sid {
                    tel.failed_sleep_session_id = 0;
                    fallback_needed = true;
                }
            }
        }
        if fallback_needed && self.sleep_source != SleepSource::None {
            self.used_tizen = false;
            self.used_webos = false;
            self.shared.used_tizen.store(false, Ordering::SeqCst);
            self.shared.used_webos.store(false, Ordering::SeqCst);
            if let (Some(ref topo), Some(ref mut bo)) = (&self.topology, &mut self.blackout) {
                bo.show_cover(topo.target.bounds);
            }
            self.add_or_update_tray(false);
        }
        self.write_state_snapshot();
    }

    fn show_context_menu(&mut self) {
        self.refresh_displays();
        self.menu_displays = self
            .topology
            .as_ref()
            .map(|t| t.all.clone())
            .unwrap_or_else(get_active_displays);

        let lang = self.settings.language;
        let s = tr(lang);
        let check = |b: bool| if b { MF_STRING | MF_CHECKED } else { MF_STRING | MF_UNCHECKED };

        let cur_target_id = self
            .topology
            .as_ref()
            .map(|t| t.target.stable_id())
            .unwrap_or_default();

        unsafe {
            let menu = CreatePopupMenu();
            let disp_sub = CreatePopupMenu();
            let target_sub = CreatePopupMenu();
            let safe_sub = CreatePopupMenu();
            let auto_sub = CreatePopupMenu();
            let method_sub = CreatePopupMenu();
            let opt_sub = CreatePopupMenu();
            let lang_sub = CreatePopupMenu();

            // Primary action
            let hk_lbl = self.current_hotkey_label();
            let toggle_base = if self.sleep_source != SleepSource::None {
                s.menu_display_on
            } else {
                s.menu_audio_only
            };
            let toggle_txt = if self.active_hotkey.is_enabled() && self.hotkey_ok {
                format!("{}   ({})", toggle_base, hk_lbl)
            } else {
                toggle_base.to_string()
            };
            AppendMenuW(
                menu,
                check(self.sleep_source != SleepSource::None),
                CMD_TOGGLE,
                to_wide(&toggle_txt).as_ptr(),
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());

            // Displays submenu (Target Display + Safe Display + Identify)
            for (idx, d) in self.menu_displays.iter().take(32).enumerate() {
                let is_cur = d.stable_id().eq_ignore_ascii_case(&cur_target_id);
                AppendMenuW(
                    target_sub,
                    check(is_cur),
                    CMD_TARGET_DISP_BASE + idx,
                    to_wide(&d.formatted_label(lang)).as_ptr(),
                );
            }
            AppendMenuW(
                disp_sub,
                MF_POPUP,
                target_sub as usize,
                to_wide(s.menu_target_display).as_ptr(),
            );

            if self.menu_displays.len() > 1 {
                AppendMenuW(
                    safe_sub,
                    check(self.settings.safe_display_id.is_empty()),
                    CMD_SAFE_AUTO,
                    to_wide(s.menu_auto_safe).as_ptr(),
                );
                for (idx, d) in self.menu_displays.iter().take(32).enumerate() {
                    if d.stable_id().eq_ignore_ascii_case(&cur_target_id) {
                        continue;
                    }
                    let is_safe = !self.settings.safe_display_id.is_empty()
                        && d.matches_hint(&self.settings.safe_display_id);
                    AppendMenuW(
                        safe_sub,
                        check(is_safe),
                        CMD_SAFE_DISP_BASE + idx,
                        to_wide(&d.formatted_label(lang)).as_ptr(),
                    );
                }
                AppendMenuW(
                    disp_sub,
                    MF_POPUP,
                    safe_sub as usize,
                    to_wide(s.menu_safe_display).as_ptr(),
                );
            } else {
                DestroyMenu(safe_sub);
            }
            AppendMenuW(disp_sub, MF_SEPARATOR, 0, null());
            AppendMenuW(
                disp_sub,
                MF_STRING,
                CMD_IDENTIFY,
                to_wide(s.menu_identify).as_ptr(),
            );
            let disp_title = if let Some(ref topo) = self.topology {
                format!("{} ([{}] {})", s.menu_displays, topo.target.index, topo.target.display_name())
            } else {
                s.menu_displays.to_string()
            };
            AppendMenuW(menu, MF_POPUP, disp_sub as usize, to_wide(&disp_title).as_ptr());

            // Auto OLED Protection submenu
            for &m in &[0u32, 5, 10, 15, 20, 30] {
                let lbl = if m == 0 {
                    s.menu_off.to_string()
                } else {
                    format!("{} {}", m, s.menu_minutes_suffix)
                };
                AppendMenuW(
                    auto_sub,
                    check(self.settings.auto_idle_minutes == m),
                    CMD_IDLE_BASE + m as usize,
                    to_wide(&lbl).as_ptr(),
                );
            }
            AppendMenuW(auto_sub, MF_SEPARATOR, 0, null());
            AppendMenuW(
                auto_sub,
                check(self.settings.independent_oled_idle),
                CMD_INDEP_OLED,
                to_wide(s.menu_indep_idle).as_ptr(),
            );
            AppendMenuW(
                auto_sub,
                check(self.settings.auto_wake_on_activity),
                CMD_AUTO_WAKE,
                to_wide(s.menu_auto_wake).as_ptr(),
            );
            let auto_title = if self.settings.auto_idle_minutes > 0 {
                format!(
                    "{} ({} {})",
                    s.menu_auto_protect, self.settings.auto_idle_minutes, s.menu_minutes_suffix
                )
            } else {
                format!("{} ({})", s.menu_auto_protect, s.menu_off)
            };
            AppendMenuW(menu, MF_POPUP, auto_sub as usize, to_wide(&auto_title).as_ptr());

            // Panel Off Method submenu
            AppendMenuW(
                method_sub,
                check(self.settings.panel_method == PanelMethod::Tizen),
                CMD_METHOD_TIZEN,
                to_wide(s.menu_method_tizen).as_ptr(),
            );
            AppendMenuW(
                method_sub,
                check(self.settings.panel_method == PanelMethod::WebOs),
                CMD_METHOD_WEBOS,
                to_wide(s.menu_method_webos).as_ptr(),
            );
            AppendMenuW(
                method_sub,
                check(self.settings.panel_method == PanelMethod::Blackout),
                CMD_METHOD_BLACKOUT,
                to_wide(s.menu_method_blackout).as_ptr(),
            );
            AppendMenuW(
                menu,
                MF_POPUP,
                method_sub as usize,
                to_wide(s.menu_panel_method).as_ptr(),
            );

            // Options submenu
            AppendMenuW(
                opt_sub,
                check(self.settings.lock_cursor),
                CMD_LOCK_CURSOR,
                to_wide(s.menu_lock_cursor).as_ptr(),
            );
            AppendMenuW(
                opt_sub,
                check(self.settings.rescue_windows),
                CMD_RESCUE_WINDOWS,
                to_wide(s.menu_rescue_windows).as_ptr(),
            );
            AppendMenuW(
                opt_sub,
                check(self.settings.eco_60hz),
                CMD_ECO_60HZ,
                to_wide(s.menu_eco_60hz).as_ptr(),
            );
            AppendMenuW(opt_sub, MF_SEPARATOR, 0, null());
            let hk_menu_lbl = format!("{}  ({})", s.menu_hotkey_cfg, self.current_hotkey_label());
            AppendMenuW(
                opt_sub,
                MF_STRING,
                CMD_HOTKEY_CFG,
                to_wide(&hk_menu_lbl).as_ptr(),
            );
            AppendMenuW(
                opt_sub,
                check(is_startup_enabled()),
                CMD_STARTUP,
                to_wide(s.menu_startup).as_ptr(),
            );
            AppendMenuW(menu, MF_POPUP, opt_sub as usize, to_wide(s.menu_options).as_ptr());

            // Language submenu
            AppendMenuW(
                lang_sub,
                check(lang == Lang::Tr),
                CMD_LANG_TR,
                to_wide("Türkçe").as_ptr(),
            );
            AppendMenuW(
                lang_sub,
                check(lang == Lang::En),
                CMD_LANG_EN,
                to_wide("English").as_ptr(),
            );
            AppendMenuW(menu, MF_POPUP, lang_sub as usize, to_wide(s.menu_language).as_ptr());

            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, CMD_STATUS, to_wide(s.menu_status).as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_WIZARD, to_wide(s.menu_wizard).as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, CMD_EXIT, to_wide(s.menu_exit).as_ptr());

            let mut pt: POINT = zeroed();
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.hwnd);
            TrackPopupMenuEx(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                self.hwnd,
                null(),
            );
            DestroyMenu(menu);
        }
    }

    fn handle_command(&mut self, id: usize) {
        match id {
            CMD_TOGGLE => self.toggle_manual(),
            CMD_IDENTIFY => {
                let disps = get_active_displays();
                identify::show_display_badges(&disps, 2500);
            }
            CMD_SAFE_AUTO => {
                self.settings.safe_display_id.clear();
                self.settings.save();
                self.refresh_displays();
                self.write_state_snapshot();
            }
            x if x >= CMD_TARGET_DISP_BASE && x < CMD_TARGET_DISP_BASE + 32 => {
                let idx = x - CMD_TARGET_DISP_BASE;
                if let Some(d) = self.menu_displays.get(idx).cloned() {
                    if self.sleep_source != SleepSource::None {
                        self.restore_all(true);
                    }
                    let new_id = d.stable_id();
                    self.settings.target_display_id = new_id.clone();
                    if self.settings.safe_display_id.eq_ignore_ascii_case(&new_id) {
                        self.settings.safe_display_id.clear();
                    }
                    self.settings.save();
                    self.refresh_displays();
                    self.shared.reset_activity_flag.store(true, Ordering::SeqCst);
                    self.add_or_update_tray(false);
                    self.write_state_snapshot();
                }
            }
            x if x >= CMD_SAFE_DISP_BASE && x < CMD_SAFE_DISP_BASE + 32 => {
                let idx = x - CMD_SAFE_DISP_BASE;
                if let Some(d) = self.menu_displays.get(idx).cloned() {
                    self.settings.safe_display_id = d.stable_id();
                    self.settings.save();
                    self.refresh_displays();
                    self.write_state_snapshot();
                }
            }
            CMD_METHOD_TIZEN => {
                self.settings.panel_method = PanelMethod::Tizen;
                self.settings.save();
                self.write_state_snapshot();
            }
            CMD_METHOD_WEBOS => {
                self.settings.panel_method = PanelMethod::WebOs;
                self.settings.save();
                self.write_state_snapshot();
            }
            CMD_METHOD_BLACKOUT => {
                self.settings.panel_method = PanelMethod::Blackout;
                self.settings.save();
                self.write_state_snapshot();
            }
            CMD_LOCK_CURSOR => {
                self.settings.lock_cursor = !self.settings.lock_cursor;
                self.settings.save();
                if self.sleep_source == SleepSource::Manual {
                    if self.settings.lock_cursor {
                        if let Some(ref topo) = self.topology {
                            let allowed: Vec<Bounds> =
                                topo.allowed_others.iter().map(|d| d.bounds).collect();
                            mouse_lock::install(topo.target.bounds, &allowed);
                        }
                    } else {
                        mouse_lock::uninstall();
                    }
                }
                self.write_state_snapshot();
            }
            CMD_RESCUE_WINDOWS => {
                self.settings.rescue_windows = !self.settings.rescue_windows;
                self.settings.save();
                self.write_state_snapshot();
            }
            CMD_ECO_60HZ => {
                self.settings.eco_60hz = !self.settings.eco_60hz;
                self.settings.save();
                self.write_state_snapshot();
            }
            CMD_INDEP_OLED => {
                self.settings.independent_oled_idle = !self.settings.independent_oled_idle;
                self.settings.save();
                self.sync_shared_settings();
                self.write_state_snapshot();
            }
            CMD_AUTO_WAKE => {
                self.settings.auto_wake_on_activity = !self.settings.auto_wake_on_activity;
                self.settings.save();
                self.sync_shared_settings();
                self.write_state_snapshot();
            }
            CMD_LANG_TR => {
                self.settings.language = Lang::Tr;
                self.settings.save();
                self.sync_shared_settings();
                self.add_or_update_tray(false);
                self.write_state_snapshot();
            }
            CMD_LANG_EN => {
                self.settings.language = Lang::En;
                self.settings.save();
                self.sync_shared_settings();
                self.add_or_update_tray(false);
                self.write_state_snapshot();
            }
            CMD_WIZARD => self.open_or_focus_wizard(),
            CMD_HOTKEY_CFG => self.open_or_focus_hotkey_dlg(),
            CMD_STATUS => {
                let lang = self.settings.language;
                let s = tr(lang);
                let tel = self
                    .shared
                    .telemetry
                    .lock()
                    .map(|t| t.clone())
                    .unwrap_or_default();
                let passive_str = if self.settings.auto_idle_minutes > 0 {
                    let sec = tel.passive_sec as u32;
                    format!("{:02}:{:02} / {:02}:00", sec / 60, sec % 60, self.settings.auto_idle_minutes)
                } else {
                    s.menu_off.to_string()
                };
                let target_lbl = self
                    .topology
                    .as_ref()
                    .map(|t| t.target.formatted_label(lang))
                    .unwrap_or_else(|| "—".to_string());
                let safe_lbl = self
                    .topology
                    .as_ref()
                    .and_then(|t| t.safe_rescue.as_ref().map(|d| d.formatted_label(lang)))
                    .unwrap_or_else(|| s.st_single_display.to_string());
                let target_name = self
                    .topology
                    .as_ref()
                    .map(|t| t.target.friendly_name.clone())
                    .unwrap_or_default();
                let hk_status = if !self.active_hotkey.is_enabled() {
                    s.hk_none.to_string()
                } else if self.hotkey_ok {
                    self.current_hotkey_label()
                } else {
                    format!("{} ({})", self.current_hotkey_label(), s.hk_status_conflict)
                };
                let method_lbl = match self.settings.panel_method {
                    PanelMethod::Tizen if !self.tizen_cfg.is_configured() => {
                        format!("{} ({} -> {})", s.menu_method_tizen, s.st_not_paired, s.menu_method_blackout)
                    }
                    PanelMethod::Tizen => s.menu_method_tizen.to_string(),
                    PanelMethod::WebOs if !self.webos_cfg.is_configured() => {
                        format!("{} ({} -> {})", s.menu_method_webos, s.st_not_paired, s.menu_method_blackout)
                    }
                    PanelMethod::WebOs => s.menu_method_webos.to_string(),
                    PanelMethod::Blackout => s.menu_method_blackout.to_string(),
                };
                let pre = format!(
                    "{} v5.3-beta.1\n\n{}: {}\n{}: {}\n{}: {}\n{}: {}\n{}: {}\n{}: {}\n{}: {:.1}%\n{}: {}\n{}: {} ms",
                    s.app_name,
                    s.st_state,
                    if self.sleep_source != SleepSource::None { s.st_panel_off } else { s.st_display_on },
                    s.st_target_display,
                    target_lbl,
                    s.st_safe_display,
                    safe_lbl,
                    s.st_method,
                    method_lbl,
                    s.st_auto_timer,
                    passive_str,
                    s.st_media_guard,
                    if tel.os_display_required { s.st_media_active } else { s.st_media_idle },
                    s.st_motion,
                    tel.motion_pct,
                    s.st_hotkey,
                    hk_status,
                    s.st_startup_time,
                    self.cold_start_ms,
                );
                let _ = self.tizen_tx.send(TizenJob::FetchStatusDialog(
                    self.tizen_cfg.clone(),
                    WebOsConfig::load(),
                    self.settings.panel_method,
                    pre,
                    target_name,
                    lang,
                ));
            }
            CMD_STARTUP => {
                set_startup_enabled(!is_startup_enabled());
            }
            CMD_EXIT => {
                self.restore_all(true);
                unsafe {
                    PostQuitMessage(0);
                }
            }
            x if x >= CMD_IDLE_BASE && x <= CMD_IDLE_BASE + 240 => {
                self.settings.auto_idle_minutes = (x - CMD_IDLE_BASE) as u32;
                self.settings.save();
                self.sync_shared_settings();
                self.shared
                    .test_idle_override_sec
                    .store(0, Ordering::SeqCst);
                self.shared
                    .reset_activity_flag
                    .store(true, Ordering::SeqCst);
                self.add_or_update_tray(false);
                self.write_state_snapshot();
            }
            _ => {}
        }
    }

    fn write_state_snapshot(&self) {
        let tel = self
            .shared
            .telemetry
            .lock()
            .map(|t| t.clone())
            .unwrap_or_default();
        let (disp_count, disp_str, safe_str) = match &self.topology {
            Some(topo) => {
                let d = &topo.target;
                let t = format!(
                    "[{}] {} ({}) {}x{}@{}Hz @ ({},{})",
                    d.index, d.display_name(), d.gdi_name, d.bounds.w, d.bounds.h, d.refresh_rate, d.bounds.x, d.bounds.y
                );
                let sf = match &topo.safe_rescue {
                    Some(sd) => format!("[{}] {} ({})", sd.index, sd.display_name(), sd.gdi_name),
                    None => "SingleDisplay".to_string(),
                };
                (topo.all.len(), t, sf)
            }
            None => (0, "NotFound".to_string(), "None".to_string()),
        };
        let mode_str = if self.sleep_source == SleepSource::None {
            "DisplayOn".to_string()
        } else if self.used_webos {
            format!("WebOSScreenOff_{}", self.sleep_source.label())
        } else if self.used_tizen {
            format!("TizenHardwarePictureOff_{}", self.sleep_source.label())
        } else {
            format!("OLEDBlackout_{}", self.sleep_source.label())
        };
        let target_sec = if tel.target_sec > 0 {
            tel.target_sec
        } else {
            self.settings.auto_idle_minutes * 60
        };
        let audio_s = if tel.cached_audio_status.is_empty() {
            let dname = self
                .topology
                .as_ref()
                .map(|t| t.target.friendly_name.as_str())
                .unwrap_or("");
            audio::get_target_audio_status(dname, self.settings.language)
        } else {
            tel.cached_audio_status
        };

        let txt = format!(
            "Version=5.3.0-beta.1-Rust\r\nLanguage={}\r\nTrayIconPx={}\r\nColdStartMs={}\r\nDisplayCount={}\r\nTargetDisplay={}\r\nSafeDisplay={}\r\nMode={}\r\nSleepSource={}\r\nAutoIdleMinutes={}\r\nIndependentOledIdle={}\r\nAutoWakeOnActivity={}\r\nOledPassiveSeconds={:.1}/{}\r\nOsDisplayRequired={}\r\nOledMotionPct={:.2}% ({}ms)\r\nLastActivityReason={}\r\nTizenIP={}\r\nTizenLastCmd={}\r\nWebOsIP={}\r\nHotkey={} ({})\r\nTargetAudio={}\r\nCursorLock={}\r\nRescuedWindows={}\r\n",
            self.settings.language.code(),
            self.tray_icon_px,
            self.cold_start_ms,
            disp_count,
            disp_str,
            safe_str,
            mode_str,
            self.sleep_source.label(),
            self.settings.auto_idle_minutes,
            self.settings.independent_oled_idle,
            self.settings.auto_wake_on_activity,
            tel.passive_sec,
            target_sec,
            tel.os_display_required,
            tel.motion_pct,
            tel.sample_ms,
            tel.last_reason,
            if self.tizen_cfg.is_configured() { &self.tizen_cfg.ip } else { "NotConfigured" },
            tel.last_tizen_cmd,
            if self.webos_cfg.is_configured() { &self.webos_cfg.ip } else { "NotConfigured" },
            self.current_hotkey_label(),
            if !self.active_hotkey.is_enabled() {
                "Disabled"
            } else if self.hotkey_ok {
                "OK"
            } else {
                "Conflict"
            },
            audio_s,
            mouse_lock::is_locked(),
            self.rescuer.count(),
        );
        write_state_atomic(&txt);
    }
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppController;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let app = &mut *ptr;

    if app.taskbar_created_msg != 0 && msg == app.taskbar_created_msg {
        app.rebuild_tray_icons_if_needed();
        app.add_or_update_tray(true);
        return 0;
    }

    match msg {
        WM_HOTKEY if wparam as i32 == HOTKEY_ID => {
            app.toggle_manual();
            0
        }
        WM_TRAYICON => {
            let ev = (lparam & 0xFFFF) as u32;
            if ev == WM_LBUTTONDBLCLK {
                app.toggle_manual();
            } else if ev == WM_RBUTTONUP {
                app.show_context_menu();
            }
            0
        }
        WM_COMMAND => {
            app.handle_command(wparam & 0xFFFF);
            0
        }
        WM_TIMER if wparam == TIMER_GUARD_ID => {
            app.on_guard_timer();
            0
        }
        WM_DISPLAYCHANGE => {
            app.refresh_displays();
            app.rebuild_tray_icons_if_needed();
            app.add_or_update_tray(false);
            if app.sleep_source != SleepSource::None {
                if let (Some(ref topo), Some(ref mut bo)) = (&app.topology, &mut app.blackout) {
                    if bo.is_visible() {
                        bo.show_cover(topo.target.bounds);
                    }
                }
            }
            0
        }
        WM_APP_IPC => {
            match wparam {
                IPC_TOGGLE => app.toggle_manual(),
                IPC_AUDIO_ONLY => app.enter_sleep(SleepSource::Manual),
                IPC_DISPLAY_ON => app.restore_all(true),
                IPC_WIZARD => app.open_or_focus_wizard(),
                IPC_IDENTIFY => {
                    let disps = get_active_displays();
                    identify::show_display_badges(&disps, 2500);
                }
                IPC_HOTKEY => app.open_or_focus_hotkey_dlg(),
                IPC_TEST_IDLE_6S => {
                    app.shared
                        .test_idle_override_sec
                        .store(6, Ordering::SeqCst);
                    app.shared
                        .reset_activity_flag
                        .store(true, Ordering::SeqCst);
                    app.write_state_snapshot();
                }
                IPC_REFRESH_STATE => app.write_state_snapshot(),
                IPC_QUIT => {
                    app.restore_all(true);
                    PostQuitMessage(0);
                }
                _ => {}
            }
            0
        }
        WM_APP_TIZEN_DONE => {
            app.on_tizen_done(wparam);
            0
        }
        WM_APP_AUTO_SLEEP => {
            let src = SleepSource::from_u8(wparam as u8);
            if src != SleepSource::None {
                app.enter_sleep(src);
            }
            0
        }
        WM_APP_AUTO_WAKE => {
            if app.sleep_source == SleepSource::AutoPcIdle
                || app.sleep_source == SleepSource::AutoOledPassive
            {
                app.restore_all(true);
            }
            0
        }
        WM_APP_REMOTE_WOKE => {
            if wparam != 0
                && wparam == app.sleep_session_id
                && app.sleep_source != SleepSource::None
                && (app.used_tizen || app.used_webos)
            {
                app.restore_all(false);
            }
            0
        }
        WM_APP_STATUS_READY => {
            let txt = app
                .shared
                .telemetry
                .lock()
                .ok()
                .and_then(|mut t| t.status_dialog_text.take());
            if let Some(msg_txt) = txt {
                let s = tr(app.settings.language);
                let title = to_wide(s.app_name);
                let body = to_wide(&msg_txt);
                MessageBoxW(
                    null_mut(),
                    body.as_ptr(),
                    title.as_ptr(),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            0
        }
        WM_APP_WIZARD_APPLIED => {
            app.on_wizard_applied();
            0
        }
        WM_APP_WIZARD_CLOSED => {
            app.wizard_hwnd = null_mut();
            0
        }
        WM_APP_HOTKEY_SAVED => {
            let spec = HotkeySpec::unpack(wparam);
            app.settings.hotkey_mods = spec.mods;
            app.settings.hotkey_vk = spec.vk;
            app.settings.save();
            app.active_hotkey = spec;
            app.hotkey_ok = true;
            if !app.wizard_hwnd.is_null() && IsWindow(app.wizard_hwnd) != 0 {
                let btn = windows_sys::Win32::UI::WindowsAndMessaging::GetDlgItem(
                    app.wizard_hwnd,
                    2408,
                );
                if !btn.is_null() {
                    let s = tr(app.settings.language);
                    let lbl = format!("{} ({})", s.menu_hotkey_cfg, app.current_hotkey_label());
                    windows_sys::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                        btn,
                        to_wide(&lbl).as_ptr(),
                    );
                }
            }
            app.add_or_update_tray(false);
            app.write_state_snapshot();
            0
        }
        WM_APP_HOTKEY_CLOSED => {
            app.hotkey_dlg_hwnd = null_mut();
            // Re-register active hotkey cleanly (e.g. if user cancelled without saving)
            app.register_configured_hotkey();
            app.add_or_update_tray(false);
            app.write_state_snapshot();
            0
        }
        WM_ENDSESSION => {
            app.restore_all(true);
            0
        }
        WM_DESTROY => {
            app.shared.running.store(false, Ordering::SeqCst);
            SetEvent(app.shutdown_event);
            if !app.wizard_hwnd.is_null() && IsWindow(app.wizard_hwnd) != 0 {
                DestroyWindow(app.wizard_hwnd);
            }
            if !app.hotkey_dlg_hwnd.is_null() && IsWindow(app.hotkey_dlg_hwnd) != 0 {
                DestroyWindow(app.hotkey_dlg_hwnd);
            }
            UnregisterHotKey(hwnd, HOTKEY_ID);
            app.restore_all(true);
            app.remove_tray();
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn spawn_tizen_worker(
    rx: Receiver<TizenJob>,
    hwnd_raw: isize,
    shared: Arc<SharedMonitorState>,
) {
    thread::Builder::new()
        .name("tizen-worker".to_string())
        .spawn(move || {
            while let Ok(job) = rx.recv() {
                if !shared.running.load(Ordering::Relaxed) {
                    break;
                }
                match job {
                    TizenJob::SendPictureOff(cfg, sid) => {
                        let res = tizen::send_key(&cfg, "KEY_PICTURE_OFF");
                        if let Ok(mut tel) = shared.telemetry.lock() {
                            match res {
                                Ok(s) => {
                                    tel.last_tizen_cmd = s;
                                    if tel.failed_sleep_session_id == sid {
                                        tel.failed_sleep_session_id = 0;
                                    }
                                }
                                Err(e) => {
                                    tel.last_tizen_cmd = e;
                                    tel.failed_sleep_session_id = sid;
                                }
                            }
                        }
                        unsafe {
                            PostMessageW(hwnd_raw as HWND, WM_APP_TIZEN_DONE, sid, 0);
                        }
                    }
                    TizenJob::SendExit(cfg) => {
                        let mut res = tizen::send_key(&cfg, "KEY_EXIT");
                        thread::sleep(Duration::from_millis(350));
                        if tizen::get_power_state(&cfg).as_deref() == Some("pictureoff") {
                            res = tizen::send_key(&cfg, "KEY_RETURN");
                        }
                        if let Ok(mut tel) = shared.telemetry.lock() {
                            tel.last_tizen_cmd = match res {
                                Ok(s) => s,
                                Err(e) => e,
                            };
                        }
                        unsafe {
                            PostMessageW(hwnd_raw as HWND, WM_APP_TIZEN_DONE, 0, 0);
                        }
                    }
                    TizenJob::CheckRemoteWake(cfg, sid) => {
                        if shared.sleep_session_id.load(Ordering::SeqCst) == sid
                            && tizen::get_power_state(&cfg).as_deref() == Some("on")
                            && shared.sleep_session_id.load(Ordering::SeqCst) == sid
                        {
                            unsafe {
                                PostMessageW(hwnd_raw as HWND, WM_APP_REMOTE_WOKE, sid, 0);
                            }
                        }
                        shared.wake_check_in_flight.store(false, Ordering::SeqCst);
                    }
                    TizenJob::WebOsOff(cfg, sid) => {
                        let res = webos::turn_off_screen(&cfg);
                        if let Ok(mut tel) = shared.telemetry.lock() {
                            match res {
                                Ok(s) => {
                                    tel.last_tizen_cmd = s;
                                    if tel.failed_sleep_session_id == sid {
                                        tel.failed_sleep_session_id = 0;
                                    }
                                }
                                Err(e) => {
                                    tel.last_tizen_cmd = e;
                                    tel.failed_sleep_session_id = sid;
                                }
                            }
                        }
                        unsafe {
                            PostMessageW(hwnd_raw as HWND, WM_APP_TIZEN_DONE, sid, 0);
                        }
                    }
                    TizenJob::WebOsOn(cfg) => {
                        let res = webos::turn_on_screen(&cfg);
                        if let Ok(mut tel) = shared.telemetry.lock() {
                            tel.last_tizen_cmd = match res {
                                Ok(s) => s,
                                Err(e) => e,
                            };
                        }
                        unsafe {
                            PostMessageW(hwnd_raw as HWND, WM_APP_TIZEN_DONE, 0, 0);
                        }
                    }
                    TizenJob::WebOsCheckWake(cfg, sid) => {
                        if shared.sleep_session_id.load(Ordering::SeqCst) == sid
                            && webos::get_power_state(&cfg).as_deref() == Some("on")
                            && shared.sleep_session_id.load(Ordering::SeqCst) == sid
                        {
                            unsafe {
                                PostMessageW(hwnd_raw as HWND, WM_APP_REMOTE_WOKE, sid, 0);
                            }
                        }
                        shared.wake_check_in_flight.store(false, Ordering::SeqCst);
                    }
                    TizenJob::FetchStatusDialog(cfg, wcfg, method, prefix, target_name, lang) => {
                        let s = tr(lang);
                        let (label, link_line) = if method == PanelMethod::WebOs {
                            let line = if wcfg.is_configured() {
                                let p = webos::get_power_state(&wcfg)
                                    .unwrap_or_else(|| s.st_unreachable.to_string());
                                format!("{} ({})", wcfg.ip, p)
                            } else {
                                s.st_not_paired.to_string()
                            };
                            (s.st_webos, line)
                        } else {
                            let line = if cfg.is_configured() {
                                let p = tizen::get_power_state(&cfg)
                                    .unwrap_or_else(|| s.st_unreachable.to_string());
                                format!("{} ({})", cfg.ip, p)
                            } else {
                                s.st_not_paired.to_string()
                            };
                            (s.st_tizen, line)
                        };
                        let aud = audio::get_target_audio_status(&target_name, lang);
                        let full = format!(
                            "{}\n\n{}: {}\n{}: {}",
                            prefix, label, link_line, s.st_audio, aud
                        );
                        if let Ok(mut tel) = shared.telemetry.lock() {
                            tel.cached_audio_status = aud;
                            tel.status_dialog_text = Some(full);
                        }
                        unsafe {
                            PostMessageW(hwnd_raw as HWND, WM_APP_STATUS_READY, 0, 0);
                        }
                    }
                }
            }
        })
        .ok();
}

fn spawn_monitor_worker(
    hwnd_raw: isize,
    shared: Arc<SharedMonitorState>,
    tizen_tx: Sender<TizenJob>,
) {
    thread::Builder::new()
        .name("oled-monitor".to_string())
        .spawn(move || {
            let mut detector = MotionDetector::new();
            let mut last_activity = Instant::now();
            let mut tick: u64 = 0;
            let mut last_disp_req = false;
            let mut last_reason = tr(shared.lang()).rsn_started.to_string();

            let dname = shared
                .telemetry
                .lock()
                .map(|t| t.target_display_name.clone())
                .unwrap_or_default();
            let init_audio = audio::get_target_audio_status(&dname, shared.lang());
            if let Ok(mut tel) = shared.telemetry.lock() {
                tel.cached_audio_status = init_audio;
                tel.last_reason = last_reason.clone();
            }

            while shared.running.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_secs(1));
                if !shared.running.load(Ordering::Relaxed) {
                    break;
                }
                tick = tick.wrapping_add(1);
                let s = tr(shared.lang());

                if shared.reset_activity_flag.swap(false, Ordering::SeqCst) {
                    last_activity = Instant::now();
                    if let Some(ref mut d) = detector {
                        d.reset();
                    }
                }

                let target = shared.target_bounds();
                if target.w <= 0 || target.h <= 0 {
                    continue;
                }

                let sleep_src = SleepSource::from_u8(shared.sleep_source.load(Ordering::Relaxed));
                let os_idle = os_idle_seconds();

                let cursor_on_target = unsafe {
                    let mut pt: POINT = zeroed();
                    GetCursorPos(&mut pt) != 0 && target.contains(pt.x, pt.y)
                };

                if sleep_src != SleepSource::None {
                    let slept_sec = shared
                        .slept_at
                        .lock()
                        .map(|t| t.elapsed().as_secs_f64())
                        .unwrap_or(0.0);

                    let sid = shared.sleep_session_id.load(Ordering::SeqCst);
                    if sid != 0 && slept_sec >= 3.0 && tick % 2 == 0 {
                        if shared.used_tizen.load(Ordering::Relaxed) {
                            let cfg = TizenConfig::load();
                            if cfg.is_configured()
                                && shared
                                    .wake_check_in_flight
                                    .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                                    .is_ok()
                                && tizen_tx.send(TizenJob::CheckRemoteWake(cfg, sid)).is_err()
                            {
                                shared.wake_check_in_flight.store(false, Ordering::SeqCst);
                            }
                        } else if shared.used_webos.load(Ordering::Relaxed) {
                            let cfg = WebOsConfig::load();
                            if cfg.is_configured()
                                && shared
                                    .wake_check_in_flight
                                    .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                                    .is_ok()
                                && tizen_tx.send(TizenJob::WebOsCheckWake(cfg, sid)).is_err()
                            {
                                shared.wake_check_in_flight.store(false, Ordering::SeqCst);
                            }
                        }
                    }

                    if shared.auto_wake.load(Ordering::Relaxed) && slept_sec >= 2.0 {
                        if sleep_src == SleepSource::AutoPcIdle && os_idle < 2.0 {
                            if let Ok(mut tel) = shared.telemetry.lock() {
                                tel.last_reason = s.rsn_woke_afk.to_string();
                            }
                            unsafe {
                                PostMessageW(hwnd_raw as HWND, WM_APP_AUTO_WAKE, 0, 0);
                            }
                        } else if sleep_src == SleepSource::AutoOledPassive
                            && cursor_on_target
                            && os_idle < 2.0
                        {
                            if let Ok(mut tel) = shared.telemetry.lock() {
                                tel.last_reason = s.rsn_woke_cursor.to_string();
                            }
                            unsafe {
                                PostMessageW(hwnd_raw as HWND, WM_APP_AUTO_WAKE, 0, 0);
                            }
                        }
                    }
                    continue;
                }

                let override_sec = shared.test_idle_override_sec.load(Ordering::Relaxed);
                let target_sec = if override_sec > 0 {
                    override_sec
                } else {
                    shared.auto_idle_sec.load(Ordering::Relaxed)
                };

                if target_sec == 0 {
                    last_reason = s.rsn_auto_off.to_string();
                    if tick % 10 == 0 {
                        if let Ok(mut tel) = shared.telemetry.lock() {
                            tel.passive_sec = 0.0;
                            tel.target_sec = 0;
                            tel.last_reason = last_reason.clone();
                        }
                    }
                    continue;
                }

                let indep_oled = shared.indep_oled_idle.load(Ordering::Relaxed);
                let mut active_now = false;

                if os_idle < 2.5 {
                    if cursor_on_target {
                        active_now = true;
                        last_reason = s.rsn_cursor_on.to_string();
                    } else {
                        let fg_on_target = unsafe {
                            let fg = GetForegroundWindow();
                            let mut r: RECT = zeroed();
                            !fg.is_null()
                                && GetWindowRect(fg, &mut r) != 0
                                && target.contains((r.left + r.right) / 2, (r.top + r.bottom) / 2)
                        };
                        if fg_on_target {
                            active_now = true;
                            last_reason = s.rsn_focus_on.to_string();
                        } else if !indep_oled {
                            active_now = true;
                            last_reason = s.rsn_pc_active.to_string();
                        }
                    }
                }

                if !active_now && tick % 5 == 0 {
                    last_disp_req = is_os_display_required();
                    let is_fs = has_fullscreen_window_on(target);
                    let has_motion = detector
                        .as_mut()
                        .map(|d| d.sample_and_detect(target, last_disp_req))
                        .unwrap_or(false);

                    if last_disp_req && is_fs {
                        active_now = true;
                        last_reason = s.rsn_fullscreen.to_string();
                    } else if last_disp_req && has_motion {
                        active_now = true;
                        last_reason = s.rsn_playback.to_string();
                    } else if has_motion {
                        active_now = true;
                        last_reason = s.rsn_motion.to_string();
                    } else if last_disp_req && os_idle >= 15.0 && !indep_oled {
                        active_now = true;
                        last_reason = s.rsn_playback.to_string();
                    } else {
                        last_reason = s.rsn_passive.to_string();
                    }
                }

                if active_now {
                    last_activity = Instant::now();
                }

                let passive_sec = last_activity.elapsed().as_secs_f64();
                let (mpct, sms) = detector
                    .as_ref()
                    .map(|d| (d.last_motion_pct, d.last_sample_ms))
                    .unwrap_or((0.0, 0));

                if let Ok(mut tel) = shared.telemetry.lock() {
                    tel.passive_sec = passive_sec;
                    tel.target_sec = target_sec;
                    tel.os_display_required = last_disp_req;
                    tel.motion_pct = mpct;
                    tel.sample_ms = sms;
                    tel.last_reason = last_reason.clone();
                }

                if !active_now && passive_sec >= target_sec as f64 {
                    let src = if os_idle >= (target_sec.saturating_sub(10)) as f64 {
                        SleepSource::AutoPcIdle
                    } else {
                        SleepSource::AutoOledPassive
                    };
                    unsafe {
                        PostMessageW(hwnd_raw as HWND, WM_APP_AUTO_SLEEP, src as usize, 0);
                    }
                }
            }
        })
        .ok();
}

fn spawn_ipc_worker(hwnd_raw: isize, shutdown_event_raw: isize) {
    thread::Builder::new()
        .name("ipc-listener".to_string())
        .spawn(move || unsafe {
            let names = [
                ("Local\\OLEDAudioGuard_Toggle", IPC_TOGGLE),
                ("Local\\OLEDAudioGuard_AudioOnly", IPC_AUDIO_ONLY),
                ("Local\\OLEDAudioGuard_DisplayOn", IPC_DISPLAY_ON),
                ("Local\\OLEDAudioGuard_Wizard", IPC_WIZARD),
                ("Local\\OLEDAudioGuard_Identify", IPC_IDENTIFY),
                ("Local\\OLEDAudioGuard_Hotkey", IPC_HOTKEY),
                ("Local\\OLEDAudioGuard_TestIdle6s", IPC_TEST_IDLE_6S),
                ("Local\\OLEDAudioGuard_RefreshState", IPC_REFRESH_STATE),
                ("Local\\OLEDAudioGuard_Quit", IPC_QUIT),
            ];
            let mut handles: Vec<HANDLE> = Vec::with_capacity(names.len() + 1);
            for (n, _) in &names {
                let w = to_wide(n);
                let h = CreateEventW(null(), 0, 0, w.as_ptr());
                handles.push(h);
            }
            handles.push(shutdown_event_raw as HANDLE);

            loop {
                let idx = WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE);
                let i = idx as usize;
                if i == names.len() || i >= handles.len() {
                    break;
                }
                PostMessageW(hwnd_raw as HWND, WM_APP_IPC, names[i].1, 0);
            }

            for h in handles.iter().take(names.len()) {
                if !h.is_null() {
                    CloseHandle(*h);
                }
            }
        })
        .ok();
}

pub fn run_tray_app(start_in_audio_only: bool, force_wizard: bool, start_instant: Instant) {
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES,
        };
        InitCommonControlsEx(&icc);

        let hinst = GetModuleHandleW(null());
        let cls_w = to_wide("OLEDAudioGuard_MsgWnd_v5");
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(main_wnd_proc);
        wc.hInstance = hinst;
        wc.lpszClassName = cls_w.as_ptr();
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            0,
            cls_w.as_ptr(),
            to_wide("OLED Audio Guard").as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        if hwnd.is_null() {
            return;
        }

        let taskbar_msg = RegisterWindowMessageW(to_wide("TaskbarCreated").as_ptr());
        let shutdown_event = CreateEventW(null(), 1, 0, null());

        let settings = AppSettings::load();
        let tizen_cfg = TizenConfig::load();
        let need_first_run_wizard =
            force_wizard || (!settings.setup_completed && !tizen_cfg.is_configured());

        let shared = Arc::new(SharedMonitorState {
            running: AtomicBool::new(true),
            sleep_source: AtomicU8::new(0),
            sleep_session_id: AtomicUsize::new(0),
            wake_check_in_flight: AtomicBool::new(false),
            used_tizen: AtomicBool::new(false),
            used_webos: AtomicBool::new(false),
            lang_code: AtomicU8::new(if settings.language == Lang::Tr { 0 } else { 1 }),
            auto_idle_sec: AtomicU32::new(settings.auto_idle_minutes * 60),
            test_idle_override_sec: AtomicU32::new(0),
            indep_oled_idle: AtomicBool::new(settings.independent_oled_idle),
            auto_wake: AtomicBool::new(settings.auto_wake_on_activity),
            target_x: AtomicI32::new(0),
            target_y: AtomicI32::new(0),
            target_w: AtomicI32::new(0),
            target_h: AtomicI32::new(0),
            slept_at: Mutex::new(Instant::now()),
            reset_activity_flag: AtomicBool::new(false),
            telemetry: Mutex::new(TelemetrySnapshot::default()),
        });

        let (tizen_tx, tizen_rx) = mpsc::channel::<TizenJob>();
        let tray_px = icon::tray_icon_pixel_size(current_taskbar_dpi());
        let cold_start_ms = start_instant.elapsed().as_millis() as u64;
        let init_hk = settings.hotkey_spec();

        let mut controller = Box::new(AppController {
            hwnd,
            wizard_hwnd: null_mut(),
            hotkey_dlg_hwnd: null_mut(),
            taskbar_created_msg: taskbar_msg,
            settings,
            tizen_cfg,
            webos_cfg: WebOsConfig::load(),
            topology: None,
            menu_displays: Vec::new(),
            saved_refresh_rate: 0,
            sleep_source: SleepSource::None,
            sleep_session_id: 0,
            used_tizen: false,
            used_webos: false,
            hotkey_ok: false,
            active_hotkey: init_hk,
            tray_icon_px: tray_px,
            icon_on: icon::create_hicon(tray_px, false),
            icon_sleep: icon::create_hicon(tray_px, true),
            blackout: BlackoutWindow::new(),
            rescuer: WindowRescuer::new(),
            shared: Arc::clone(&shared),
            tizen_tx: tizen_tx.clone(),
            shutdown_event,
            cold_start_ms,
        });

        controller.register_configured_hotkey();
        controller.refresh_displays();
        spawn_tizen_worker(tizen_rx, hwnd as isize, Arc::clone(&shared));
        spawn_monitor_worker(hwnd as isize, Arc::clone(&shared), tizen_tx);
        spawn_ipc_worker(hwnd as isize, shutdown_event as isize);

        controller.add_or_update_tray(true);
        controller.write_state_snapshot();

        let ctrl_ptr = Box::into_raw(controller);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctrl_ptr as isize);

        if start_in_audio_only {
            PostMessageW(hwnd, WM_APP_IPC, IPC_AUDIO_ONLY, 0);
        } else if need_first_run_wizard {
            PostMessageW(hwnd, WM_APP_IPC, IPC_WIZARD, 0);
        }

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let wiz_h = (*ctrl_ptr).wizard_hwnd;
            if !wiz_h.is_null() && IsDialogMessageW(wiz_h, &msg) != 0 {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let ctrl = Box::from_raw(ctrl_ptr);
        ctrl.shared.running.store(false, Ordering::SeqCst);
        SetEvent(ctrl.shutdown_event);
        mouse_lock::uninstall();
        if !ctrl.icon_on.is_null() {
            DestroyIcon(ctrl.icon_on);
        }
        if !ctrl.icon_sleep.is_null() {
            DestroyIcon(ctrl.icon_sleep);
        }
        if !ctrl.shutdown_event.is_null() {
            CloseHandle(ctrl.shutdown_event);
        }
        DestroyWindow(hwnd);
    }
}
