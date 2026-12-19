#![windows_subsystem = "windows"]

mod audio;
mod blackout;
mod config;
mod discovery;
mod display;
mod hotkey;
mod i18n;
mod icon;
mod identify;
mod motion;
mod mouse_lock;
mod tizen;
mod tray_ui;
mod webos;
mod window_mgr;
mod wizard;

use std::ptr::null;
use std::time::Instant;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, OpenEventW, SetEvent, EVENT_MODIFY_STATE,
};

use config::to_wide;

fn signal_event(name: &str) -> bool {
    unsafe {
        let w = to_wide(name);
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, w.as_ptr());
        if h.is_null() {
            return false;
        }
        let ok = SetEvent(h) != 0;
        CloseHandle(h);
        ok
    }
}

fn main() {
    let start_instant = Instant::now();

    // ISO/IEC 25010 Fault Tolerance: guarantee mouse hook is NEVER left locked on panic
    std::panic::set_hook(Box::new(|_| {
        mouse_lock::uninstall();
    }));

    let arg = std::env::args()
        .nth(1)
        .unwrap_or_default()
        .to_ascii_lowercase();

    let ipc_event = match arg.as_str() {
        "--toggle" => Some("Local\\OLEDAudioGuard_Toggle"),
        "--audio-only" => Some("Local\\OLEDAudioGuard_AudioOnly"),
        "--display-on" => Some("Local\\OLEDAudioGuard_DisplayOn"),
        "--wizard" => Some("Local\\OLEDAudioGuard_Wizard"),
        "--hotkey" => Some("Local\\OLEDAudioGuard_Hotkey"),
        "--identify" => Some("Local\\OLEDAudioGuard_Identify"),
        "--test-idle-6s" => Some("Local\\OLEDAudioGuard_TestIdle6s"),
        "--refresh-state" => Some("Local\\OLEDAudioGuard_RefreshState"),
        "--quit" => Some("Local\\OLEDAudioGuard_Quit"),
        _ => None,
    };

    if let Some(ev_name) = ipc_event {
        if signal_event(ev_name) {
            return;
        }
        if arg == "--quit"
            || arg == "--display-on"
            || arg == "--refresh-state"
            || arg == "--identify"
            || arg == "--hotkey"
        {
            return;
        }
    }

    unsafe {
        let mutex_w = to_wide("Local\\OLEDAudioGuard_SingleInstance");
        let h_mutex = CreateMutexW(null(), 1, mutex_w.as_ptr());
        if !h_mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = signal_event(if arg == "--wizard" {
                "Local\\OLEDAudioGuard_Wizard"
            } else {
                "Local\\OLEDAudioGuard_Toggle"
            });
            CloseHandle(h_mutex);
            return;
        }

        tray_ui::run_tray_app(arg == "--audio-only", arg == "--wizard", start_instant);

        if !h_mutex.is_null() {
            CloseHandle(h_mutex);
        }
    }
}
