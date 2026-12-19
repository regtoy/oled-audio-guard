use std::fs;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};

use crate::hotkey::{DEFAULT_HOTKEY_MODS, DEFAULT_HOTKEY_VK, HotkeySpec};
use crate::i18n::Lang;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const APP_VALUE_NAME: &str = "OLEDAudioGuard";
const LEGACY_VALUES: [&str; 2] = ["SamsungOLEDAudioGuard", "G80SDAudioMode"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelMethod {
    Tizen,
    WebOs,
    Blackout,
}

impl PanelMethod {
    pub fn code(self) -> &'static str {
        match self {
            Self::Tizen => "tizen",
            Self::WebOs => "webos",
            Self::Blackout => "blackout",
        }
    }
    pub fn from_code(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "tizen" => Some(Self::Tizen),
            "webos" | "lg" | "lgwebos" => Some(Self::WebOs),
            "blackout" | "black" => Some(Self::Blackout),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppSettings {
    pub language: Lang,
    pub target_display_id: String,
    /// Empty string means Auto (Primary monitor if distinct from target, else largest other display).
    pub safe_display_id: String,
    pub setup_completed: bool,
    pub panel_method: PanelMethod,
    pub lock_cursor: bool,
    pub rescue_windows: bool,
    pub eco_60hz: bool,
    pub auto_idle_minutes: u32,
    pub independent_oled_idle: bool,
    pub auto_wake_on_activity: bool,
    pub hotkey_mods: u32,
    pub hotkey_vk: u32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Lang::detect_system(),
            target_display_id: String::new(),
            safe_display_id: String::new(),
            setup_completed: false,
            panel_method: PanelMethod::Tizen,
            lock_cursor: true,
            rescue_windows: true,
            eco_60hz: false,
            auto_idle_minutes: 15,
            independent_oled_idle: true,
            auto_wake_on_activity: true,
            hotkey_mods: DEFAULT_HOTKEY_MODS,
            hotkey_vk: DEFAULT_HOTKEY_VK,
        }
    }
}

impl AppSettings {
    pub fn hotkey_spec(&self) -> HotkeySpec {
        HotkeySpec {
            mods: self.hotkey_mods,
            vk: self.hotkey_vk,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TizenConfig {
    pub ip: String,
    pub token: String,
    pub app_name: String,
    pub device_name: String,
    pub model_name: String,
}

impl Default for TizenConfig {
    fn default() -> Self {
        Self {
            ip: String::new(),
            token: String::new(),
            app_name: "OLED Audio Guard".to_string(),
            device_name: String::new(),
            model_name: String::new(),
        }
    }
}

impl TizenConfig {
    pub fn is_configured(&self) -> bool {
        !self.ip.is_empty() && !self.token.is_empty()
    }

    pub fn load() -> Self {
        migrate_legacy_appdata_if_needed();
        let path = app_data_dir().join("tizen.json");
        let Ok(txt) = fs::read_to_string(path) else {
            return Self::default();
        };
        let ip = extract_json_str(&txt, "ip");
        let token = extract_json_str(&txt, "token");
        let app = extract_json_str(&txt, "appName");
        let device_name = extract_json_str(&txt, "deviceName");
        let model_name = extract_json_str(&txt, "modelName");
        Self {
            ip,
            token,
            app_name: if app.is_empty() {
                "OLED Audio Guard".to_string()
            } else {
                app
            },
            device_name,
            model_name,
        }
    }

    pub fn save(&self) -> bool {
        let path = app_data_dir().join("tizen.json");
        let json = format!(
            "{{\r\n  \"ip\": \"{}\",\r\n  \"token\": \"{}\",\r\n  \"appName\": \"{}\",\r\n  \"deviceName\": \"{}\",\r\n  \"modelName\": \"{}\"\r\n}}\r\n",
            escape_json(&self.ip),
            escape_json(&self.token),
            escape_json(&self.app_name),
            escape_json(&self.device_name),
            escape_json(&self.model_name),
        );
        atomic_write_file(&path, &json)
    }
}

#[derive(Debug, Clone)]
pub struct WebOsConfig {
    pub ip: String,
    pub client_key: String,
    pub port: u16,
    pub device_name: String,
}

impl Default for WebOsConfig {
    fn default() -> Self {
        Self {
            ip: String::new(),
            client_key: String::new(),
            port: 3001,
            device_name: String::new(),
        }
    }
}

impl WebOsConfig {
    pub fn is_configured(&self) -> bool {
        !self.ip.is_empty() && !self.client_key.is_empty()
    }

    pub fn load() -> Self {
        let path = app_data_dir().join("webos.json");
        let Ok(txt) = fs::read_to_string(path) else {
            return Self::default();
        };
        let ip = extract_json_str(&txt, "ip");
        let client_key = extract_json_str(&txt, "clientKey");
        let port = extract_json_str(&txt, "port")
            .parse::<u16>()
            .unwrap_or(3001);
        let device_name = extract_json_str(&txt, "deviceName");
        Self {
            ip,
            client_key,
            port: if port == 3000 { 3000 } else { 3001 },
            device_name,
        }
    }

    pub fn save(&self) -> bool {
        let path = app_data_dir().join("webos.json");
        let json = format!(
            "{{\r\n  \"ip\": \"{}\",\r\n  \"clientKey\": \"{}\",\r\n  \"port\": \"{}\",\r\n  \"deviceName\": \"{}\"\r\n}}\r\n",
            escape_json(&self.ip),
            escape_json(&self.client_key),
            self.port,
            escape_json(&self.device_name),
        );
        atomic_write_file(&path, &json)
    }
}

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

pub fn app_data_dir() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    let dir = PathBuf::from(base).join("OLEDAudioGuard");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Seamless one-time migration from earlier `%APPDATA%\SamsungOLEDAudioGuard` or `G80SDAudioMode`.
pub fn migrate_legacy_appdata_if_needed() {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    let new_dir = PathBuf::from(&base).join("OLEDAudioGuard");
    let _ = fs::create_dir_all(&new_dir);
    for legacy_name in ["SamsungOLEDAudioGuard", "G80SDAudioMode"] {
        let old_dir = PathBuf::from(&base).join(legacy_name);
        if !old_dir.is_dir() {
            continue;
        }
        for fname in ["tizen.json", "settings.ini"] {
            let src = old_dir.join(fname);
            let dst = new_dir.join(fname);
            if src.is_file() && !dst.is_file() {
                let _ = fs::copy(&src, &dst);
            }
        }
    }
}

impl AppSettings {
    pub fn parse(content: &str) -> Self {
        let mut s = Self::default();
        for line in content.lines() {
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                let v = v.trim();
                match k {
                    "Language" => {
                        if let Some(l) = Lang::from_code(v) {
                            s.language = l;
                        }
                    }
                    "TargetDisplayId" => s.target_display_id = v.to_string(),
                    "SafeDisplayId" => s.safe_display_id = v.to_string(),
                    "SetupCompleted" => s.setup_completed = v == "1",
                    "PanelMethod" => {
                        if let Some(pm) = PanelMethod::from_code(v) {
                            s.panel_method = pm;
                        }
                    }
                    "UseTizenPictureOff" => {
                        s.panel_method = if v == "1" {
                            PanelMethod::Tizen
                        } else {
                            PanelMethod::Blackout
                        };
                    }
                    "LockCursor" => s.lock_cursor = v == "1",
                    "RescueWindows" => s.rescue_windows = v == "1",
                    "Eco60Hz" => s.eco_60hz = v == "1",
                    "IndependentOledIdle" | "IndependentG8Idle" => {
                        s.independent_oled_idle = v == "1"
                    }
                    "AutoWakeOnActivity" => s.auto_wake_on_activity = v == "1",
                    "AutoIdleMinutes" => {
                        if let Ok(m) = v.parse::<u32>() {
                            if m <= 240 {
                                s.auto_idle_minutes = m;
                            }
                        }
                    }
                    "HotkeyModifiers" => {
                        if let Ok(m) = v.parse::<u32>() {
                            s.hotkey_mods = m & 0x0F;
                        }
                    }
                    "HotkeyVk" => {
                        if let Ok(vk) = v.parse::<u32>() {
                            if vk <= 0xFE {
                                s.hotkey_vk = vk;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        s
    }

    pub fn serialize(&self) -> String {
        format!(
            "Language={}\r\nTargetDisplayId={}\r\nSafeDisplayId={}\r\nSetupCompleted={}\r\nUseTizenPictureOff={}\r\nPanelMethod={}\r\nLockCursor={}\r\nRescueWindows={}\r\nEco60Hz={}\r\nAutoIdleMinutes={}\r\nIndependentOledIdle={}\r\nAutoWakeOnActivity={}\r\nHotkeyModifiers={}\r\nHotkeyVk={}\r\n",
            self.language.code(),
            self.target_display_id,
            self.safe_display_id,
            if self.setup_completed { 1 } else { 0 },
            if self.panel_method == PanelMethod::Tizen { 1 } else { 0 },
            self.panel_method.code(),
            if self.lock_cursor { 1 } else { 0 },
            if self.rescue_windows { 1 } else { 0 },
            if self.eco_60hz { 1 } else { 0 },
            self.auto_idle_minutes,
            if self.independent_oled_idle { 1 } else { 0 },
            if self.auto_wake_on_activity { 1 } else { 0 },
            self.hotkey_mods,
            self.hotkey_vk,
        )
    }

    pub fn load() -> Self {
        migrate_legacy_appdata_if_needed();
        let path = app_data_dir().join("settings.ini");
        match fs::read_to_string(path) {
            Ok(txt) => Self::parse(&txt),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        let path = app_data_dir().join("settings.ini");
        let _ = atomic_write_file(&path, &self.serialize());
    }
}

pub fn extract_json_str(json: &str, key: &str) -> String {
    let pattern = format!("\"{}\"", key);
    let Some(start) = json.find(&pattern) else {
        return String::new();
    };
    let rest = &json[start + pattern.len()..];
    let Some(colon) = rest.find(':') else {
        return String::new();
    };
    let after_colon = rest[colon + 1..].trim_start();
    if !after_colon.starts_with('"') {
        return String::new();
    }
    let inner = &after_colon[1..];
    let mut out = String::new();
    let mut escaped = false;
    for ch in inner.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            break;
        } else {
            out.push(ch);
        }
    }
    out
}

/// Atomically writes and replaces `path` on Windows using `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING)`.
pub fn atomic_write_file(path: &Path, content: &str) -> bool {
    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(".tmp");
    let tmp = PathBuf::from(tmp_os);
    if fs::write(&tmp, content).is_err() {
        return false;
    }
    let tmp_w = to_wide(&tmp.to_string_lossy());
    let dst_w = to_wide(&path.to_string_lossy());
    let moved = unsafe {
        MoveFileExW(
            tmp_w.as_ptr(),
            dst_w.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        ) != 0
    };
    if moved {
        true
    } else {
        // Fallback if MoveFileExW fails transiently
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path).is_ok()
    }
}

pub fn write_state_atomic(content: &str) {
    let path = app_data_dir().join("state.txt");
    let _ = atomic_write_file(&path, content);
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_startup_enabled() -> bool {
    unsafe {
        let key_w = to_wide(RUN_KEY);
        let mut hkey = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, key_w.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return false;
        }
        let val_w = to_wide(APP_VALUE_NAME);
        let mut typ = 0u32;
        let mut sz = 0u32;
        let rc = RegQueryValueExW(
            hkey,
            val_w.as_ptr(),
            std::ptr::null(),
            &mut typ,
            std::ptr::null_mut(),
            &mut sz,
        );
        RegCloseKey(hkey);
        rc == 0 && sz > 0
    }
}

pub fn set_startup_enabled(enable: bool) -> bool {
    unsafe {
        let key_w = to_wide(RUN_KEY);
        let val_w = to_wide(APP_VALUE_NAME);
        let mut hkey = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, key_w.as_ptr(), 0, KEY_WRITE, &mut hkey) != 0 {
            return false;
        }
        for leg in LEGACY_VALUES {
            let _ = RegDeleteValueW(hkey, to_wide(leg).as_ptr());
        }

        let ok = if enable {
            if let Ok(exe) = std::env::current_exe() {
                let quoted = format!("\"{}\"", exe.display());
                let data = to_wide(&quoted);
                RegSetValueExW(
                    hkey,
                    val_w.as_ptr(),
                    0,
                    REG_SZ,
                    data.as_ptr() as *const u8,
                    (data.len() * 2) as u32,
                ) == 0
            } else {
                false
            }
        } else {
            RegDeleteValueW(hkey, val_w.as_ptr()) == 0
        };
        RegCloseKey(hkey);
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_settings_roundtrip_v51() {
        let s = AppSettings {
            language: Lang::En,
            target_display_id: "DISPLAY_OLED_2".to_string(),
            safe_display_id: "DISPLAY_IPS_1".to_string(),
            setup_completed: true,
            panel_method: PanelMethod::WebOs,
            lock_cursor: true,
            rescue_windows: false,
            eco_60hz: true,
            auto_idle_minutes: 20,
            independent_oled_idle: false,
            auto_wake_on_activity: true,
            hotkey_mods: 6, // Ctrl + Shift
            hotkey_vk: 0x4F, // 'O'
        };
        let parsed = AppSettings::parse(&s.serialize());
        assert_eq!(parsed.language, Lang::En);
        assert_eq!(parsed.target_display_id, "DISPLAY_OLED_2");
        assert_eq!(parsed.safe_display_id, "DISPLAY_IPS_1");
        assert!(parsed.setup_completed);
        assert_eq!(parsed.panel_method, PanelMethod::WebOs);
        assert!(parsed.lock_cursor);
        assert!(!parsed.rescue_windows);
        assert!(parsed.eco_60hz);
        assert_eq!(parsed.auto_idle_minutes, 20);
        assert!(!parsed.independent_oled_idle);
        assert!(parsed.auto_wake_on_activity);
        assert_eq!(parsed.hotkey_mods, 6);
        assert_eq!(parsed.hotkey_vk, 0x4F);
    }

    #[test]
    fn test_legacy_settings_parse() {
        // Non-default UseTizenPictureOff=0 must resolve to Blackout (proves legacy key is honored)
        let legacy_off = "UseTizenPictureOff=0\r\nIndependentG8Idle=0\r\nAutoIdleMinutes=10\r\n";
        let parsed_off = AppSettings::parse(legacy_off);
        assert_eq!(parsed_off.panel_method, PanelMethod::Blackout);
        assert!(!parsed_off.independent_oled_idle);
        assert_eq!(parsed_off.auto_idle_minutes, 10);

        // Newer PanelMethod overrides backward-compat UseTizenPictureOff
        let mixed = "UseTizenPictureOff=0\r\nPanelMethod=webos\r\n";
        let parsed_mixed = AppSettings::parse(mixed);
        assert_eq!(parsed_mixed.panel_method, PanelMethod::WebOs);

        // Legacy UseTizenPictureOff=1 remains Tizen
        let legacy_on = "UseTizenPictureOff=1\r\n";
        assert_eq!(AppSettings::parse(legacy_on).panel_method, PanelMethod::Tizen);
    }

    #[test]
    fn test_extract_json_str() {
        let j = r#"{"ip": "192.168.1.50", "token": "12345678", "PowerState": "pictureoff"}"#;
        assert_eq!(extract_json_str(j, "ip"), "192.168.1.50");
        assert_eq!(extract_json_str(j, "token"), "12345678");
        assert_eq!(extract_json_str(j, "PowerState"), "pictureoff");
        assert_eq!(extract_json_str(j, "missing"), "");
    }
}
