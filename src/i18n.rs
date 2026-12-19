use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Tr,
    En,
}

impl Lang {
    pub fn detect_system() -> Self {
        unsafe {
            let lang_id = GetUserDefaultUILanguage();
            if (lang_id & 0x03FF) == 0x001F {
                Self::Tr
            } else {
                Self::En
            }
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Tr => "tr",
            Self::En => "en",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "tr" | "tr-tr" => Some(Self::Tr),
            "en" | "en-us" | "en-gb" => Some(Self::En),
            _ => None,
        }
    }
}

/// Concise, carefully chosen Microsoft-grade bilingual UI strings (TR / EN) for universal multi-monitor setups.
pub struct Strings {
    pub app_name: &'static str,

    // Tray context menu
    pub menu_audio_only: &'static str,
    pub menu_display_on: &'static str,
    pub menu_displays: &'static str,
    pub menu_target_display: &'static str,
    pub menu_safe_display: &'static str,
    pub menu_auto_safe: &'static str,
    pub menu_identify: &'static str,
    pub menu_auto_protect: &'static str,
    pub menu_off: &'static str,
    pub menu_minutes_suffix: &'static str,
    pub menu_indep_idle: &'static str,
    pub menu_auto_wake: &'static str,
    pub menu_panel_method: &'static str,
    pub menu_method_tizen: &'static str,
    pub menu_method_webos: &'static str,
    pub menu_method_blackout: &'static str,
    pub menu_options: &'static str,
    pub menu_lock_cursor: &'static str,
    pub menu_rescue_windows: &'static str,
    pub menu_eco_60hz: &'static str,
    pub menu_hotkey_cfg: &'static str,
    pub menu_startup: &'static str,
    pub menu_language: &'static str,
    pub menu_status: &'static str,
    pub menu_wizard: &'static str,
    pub menu_exit: &'static str,

    // Tray tooltips
    pub tip_active: &'static str,
    pub tip_audio_only: &'static str,
    pub tip_oled_sleep: &'static str,
    pub tip_auto_off: &'static str,

    // Status dialog labels
    pub st_state: &'static str,
    pub st_display_on: &'static str,
    pub st_panel_off: &'static str,
    pub st_target_display: &'static str,
    pub st_safe_display: &'static str,
    pub st_single_display: &'static str,
    pub st_method: &'static str,
    pub st_auto_timer: &'static str,
    pub st_media_guard: &'static str,
    pub st_media_active: &'static str,
    pub st_media_idle: &'static str,
    pub st_motion: &'static str,
    pub st_tizen: &'static str,
    pub st_webos: &'static str,
    pub st_audio: &'static str,
    pub st_hotkey: &'static str,
    pub st_startup_time: &'static str,
    pub st_not_paired: &'static str,
    pub st_unreachable: &'static str,
    pub st_audio_default: &'static str,
    pub st_audio_ready: &'static str,
    pub st_audio_missing: &'static str,

    // Setup Wizard (4 concise steps)
    pub wiz_title: &'static str,
    pub wiz_step_of: &'static str,
    pub wiz_btn_back: &'static str,
    pub wiz_btn_next: &'static str,
    pub wiz_btn_finish: &'static str,
    pub wiz_btn_cancel: &'static str,

    // Step 1: Welcome & Language
    pub wiz_s1_head: &'static str,
    pub wiz_s1_sub: &'static str,
    pub wiz_s1_desc: &'static str,
    pub wiz_s1_lang: &'static str,

    // Step 2: Displays & Network Device
    pub wiz_s2_head: &'static str,
    pub wiz_s2_sub: &'static str,
    pub wiz_s2_display: &'static str,
    pub wiz_s2_safe_display: &'static str,
    pub wiz_s2_identify: &'static str,
    pub wiz_s2_network: &'static str,
    pub wiz_s2_scan: &'static str,
    pub wiz_s2_scanning: &'static str,
    pub wiz_s2_manual_ip: &'static str,
    pub wiz_s2_found_none: &'static str,
    pub wiz_s2_found_fmt: &'static str,
    pub wiz_s2_hint: &'static str,

    // Step 3: Tizen Pairing & Permission
    pub wiz_s3_head: &'static str,
    pub wiz_s3_sub: &'static str,
    pub wiz_s3_device: &'static str,
    pub wiz_s3_status_paired: &'static str,
    pub wiz_s3_status_unpaired: &'static str,
    pub wiz_s3_status_no_ip: &'static str,
    pub wiz_s3_instruction: &'static str,
    pub wiz_s3_pair_btn: &'static str,
    pub wiz_s3_pairing: &'static str,
    pub wiz_s3_pair_ok: &'static str,
    pub wiz_s3_pair_denied: &'static str,
    pub wiz_s3_pair_timeout: &'static str,
    pub wiz_s3_pair_err: &'static str,
    pub wiz_s3_test_btn: &'static str,
    pub wiz_s3_testing: &'static str,
    pub wiz_s3_test_ok: &'static str,
    pub wiz_s3_skip_tizen: &'static str,

    // Step 4: Preferences
    pub wiz_s4_head: &'static str,
    pub wiz_s4_sub: &'static str,
    pub wiz_s4_method: &'static str,
    pub wiz_s4_idle: &'static str,
    pub wiz_s4_ready: &'static str,

    // Hotkey Dialog
    pub hk_dlg_title: &'static str,
    pub hk_dlg_head: &'static str,
    pub hk_prompt: &'static str,
    pub hk_conflict: &'static str,
    pub hk_need_mod: &'static str,
    pub hk_none: &'static str,
    pub hk_btn_reset: &'static str,
    pub hk_btn_clear: &'static str,
    pub hk_btn_save: &'static str,
    pub hk_status_conflict: &'static str,

    // Telemetry activity reasons
    pub rsn_started: &'static str,
    pub rsn_woke_user: &'static str,
    pub rsn_woke_remote: &'static str,
    pub rsn_woke_afk: &'static str,
    pub rsn_woke_cursor: &'static str,
    pub rsn_auto_off: &'static str,
    pub rsn_cursor_on: &'static str,
    pub rsn_focus_on: &'static str,
    pub rsn_pc_active: &'static str,
    pub rsn_fullscreen: &'static str,
    pub rsn_playback: &'static str,
    pub rsn_motion: &'static str,
    pub rsn_passive: &'static str,
}

const TR: Strings = Strings {
    app_name: "OLED Audio Guard",

    menu_audio_only: "Sadece Ses Modu",
    menu_display_on: "Ekranı Aç",
    menu_displays: "Ekranlar",
    menu_target_display: "Hedef Ekran (Panel)",
    menu_safe_display: "Güvenli Ekran (Pencere)",
    menu_auto_safe: "Otomatik (Ana Ekran)",
    menu_identify: "Ekranları Tanımla",
    menu_auto_protect: "Otomatik OLED Koruma",
    menu_off: "Kapalı",
    menu_minutes_suffix: "dk",
    menu_indep_idle: "Sadece hedef ekran boşta kalırsa kapat",
    menu_auto_wake: "Aktivitede otomatik uyandır",
    menu_panel_method: "Panel Kapatma Yöntemi",
    menu_method_tizen: "Samsung Tizen Donanım Kapatma",
    menu_method_webos: "LG webOS Ekran Kapatma (Beta)",
    menu_method_blackout: "Anlık Siyah Ekran (0 ms)",
    menu_options: "Seçenekler",
    menu_lock_cursor: "İmleci kapalı ekrandan uzak tut",
    menu_rescue_windows: "Pencereleri güvenli ekrana taşı",
    menu_eco_60hz: "Ses modunda 60 Hz",
    menu_hotkey_cfg: "Kısayol Tuşu...",
    menu_startup: "Windows ile başlat",
    menu_language: "Dil / Language",
    menu_status: "Durum...",
    menu_wizard: "Kurulum Sihirbazı...",
    menu_exit: "Çıkış",

    tip_active: "Ekran Açık",
    tip_audio_only: "Sadece Ses Modu",
    tip_oled_sleep: "OLED Koruma Uykusu",
    tip_auto_off: "Oto-Koruma Kapalı",

    st_state: "Durum",
    st_display_on: "Ekran Açık",
    st_panel_off: "Panel Kapalı",
    st_target_display: "Hedef Ekran",
    st_safe_display: "Güvenli Ekran",
    st_single_display: "Tek ekran",
    st_method: "Yöntem",
    st_auto_timer: "OLED Sayacı",
    st_media_guard: "İçerik Koruması",
    st_media_active: "Aktif (Medya oynatılıyor)",
    st_media_idle: "Pasif",
    st_motion: "Ekran Hareketi",
    st_tizen: "Tizen Bağlantısı",
    st_webos: "LG webOS Bağlantısı",
    st_audio: "Ses Çıkışı",
    st_hotkey: "Kısayol",
    st_startup_time: "Açılış Süresi",
    st_not_paired: "Eşleşmedi",
    st_unreachable: "Erişilemiyor",
    st_audio_default: "Aktif (Varsayılan)",
    st_audio_ready: "Aktif (Hazır)",
    st_audio_missing: "Bulunamadı",

    wiz_title: "OLED Audio Guard — Kurulum Sihirbazı",
    wiz_step_of: "Adım",
    wiz_btn_back: "< Geri",
    wiz_btn_next: "İleri >",
    wiz_btn_finish: "Tamamla",
    wiz_btn_cancel: "İptal",

    wiz_s1_head: "Hoş Geldiniz",
    wiz_s1_sub: "Kurulum dilini seçin",
    wiz_s1_desc: "Tizen ve OLED ekranların ses çıkışını kesmeden panelini kapatır, çoklu monitör ortamında pencerelerinizi korur ve boşta kalmalarda ekranı otomatik uyutur.",
    wiz_s1_lang: "Uygulama Dili",

    wiz_s2_head: "Ekran Seçimi ve Ağ Cihazı",
    wiz_s2_sub: "Korunacak ekranı, güvenli ekranı ve Tizen cihazını seçin",
    wiz_s2_display: "Hedef Ekran (Panel Kapatılacak)",
    wiz_s2_safe_display: "Güvenli Ekran (Pencerelerin Taşınacağı)",
    wiz_s2_identify: "Tanımla",
    wiz_s2_network: "Ağdaki Tizen / LG webOS Cihazları (İsteğe Bağlı)",
    wiz_s2_scan: "Ağda Tara",
    wiz_s2_scanning: "Taranıyor...",
    wiz_s2_manual_ip: "Cihaz IP",
    wiz_s2_found_none: "Tizen/webOS cihazı bulunamadı. IP girebilir veya Siyah Ekran modunu seçebilirsiniz.",
    wiz_s2_found_fmt: "cihaz bulundu. Listeden seçin.",
    wiz_s2_hint: "Donanım panel kapatma için ekran ve PC aynı yerel ağda olmalıdır.",

    wiz_s3_head: "Akıllı Ekran Eşleştirme",
    wiz_s3_sub: "Tizen veya LG webOS donanım panel kontrolü için izin verin",
    wiz_s3_device: "Seçili Cihaz",
    wiz_s3_status_paired: "Eşleşti — Kalıcı izin kayıtlı",
    wiz_s3_status_unpaired: "Henüz eşleşmedi",
    wiz_s3_status_no_ip: "Cihaz seçilmedi — Tüm OLED ekranlarda Anlık Siyah Ekran kullanılabilir",
    wiz_s3_instruction: "Eşleştir'e tıklayın ve TV/monitör ekranında beliren izin penceresini kumanda ile onaylayın (LG webOS için TV'de LG Connect Apps açık olmalıdır).",
    wiz_s3_pair_btn: "Eşleştir",
    wiz_s3_pairing: "Ekrandan onay bekleniyor (kumandadan İzin Ver / Allow'a basın)...",
    wiz_s3_pair_ok: "Eşleştirme başarılı. Kalıcı anahtar kaydedildi.",
    wiz_s3_pair_denied: "İzin reddedildi. Tekrar deneyin.",
    wiz_s3_pair_timeout: "Zaman aşımı. Ekran açıkken tekrar deneyin.",
    wiz_s3_pair_err: "Bağlantı kurulamadı. IP, protokol ve ağı kontrol edin.",
    wiz_s3_test_btn: "Paneli Test Et",
    wiz_s3_testing: "Panel 2 saniyeliğine kapatılıyor...",
    wiz_s3_test_ok: "Test başarılı — Donanım panel kontrolü hazır.",
    wiz_s3_skip_tizen: "Ağ kontrolünü atla (Anlık Siyah Ekran — tüm OLED ekranlarla uyumlu)",

    wiz_s4_head: "İlk Ayarlar",
    wiz_s4_sub: "Koruma ve çoklu ekran davranışını belirleyin",
    wiz_s4_method: "Panel Kapatma Yöntemi",
    wiz_s4_idle: "Otomatik OLED Koruma Süresi",
    wiz_s4_ready: "Tamamla'ya bastığınızda ayarlar kaydedilir ve uygulama sistem tepsisinde çalışır.",

    hk_dlg_title: "OLED Audio Guard — Kısayol Tuşu",
    hk_dlg_head: "Kısayol Tuşu Belirle",
    hk_prompt: "İstediğiniz tuş kombinasyonuna basın (ör. Ctrl + Shift + O veya Alt + F9).",
    hk_conflict: "Bu kısayol başka bir uygulama tarafından kullanılıyor. Farklı bir kombinasyon deneyin.",
    hk_need_mod: "Harf/rakam tuşları için en az bir yardımcı tuş (Ctrl, Alt, Shift veya Win) gereklidir.",
    hk_none: "Kapalı",
    hk_btn_reset: "Varsayılan",
    hk_btn_clear: "Temizle",
    hk_btn_save: "Kaydet",
    hk_status_conflict: "Çakışma — Seçeneklerden değiştirin",

    rsn_started: "Hazır",
    rsn_woke_user: "Uyandırıldı",
    rsn_woke_remote: "Kumanda ile uyandırıldı",
    rsn_woke_afk: "Kullanıcı döndü",
    rsn_woke_cursor: "İmleç hedef ekrana geçti",
    rsn_auto_off: "Otomatik koruma kapalı",
    rsn_cursor_on: "İmleç hedef ekranda",
    rsn_focus_on: "Aktif pencere hedef ekranda",
    rsn_pc_active: "Sistem aktif",
    rsn_fullscreen: "Tam ekran içerik",
    rsn_playback: "Medya oynatılıyor",
    rsn_motion: "Ekran hareketi algılandı",
    rsn_passive: "Pasif",
};

const EN: Strings = Strings {
    app_name: "OLED Audio Guard",

    menu_audio_only: "Audio-Only Mode",
    menu_display_on: "Turn Display On",
    menu_displays: "Displays",
    menu_target_display: "Target Display (Panel)",
    menu_safe_display: "Safe Display (Windows)",
    menu_auto_safe: "Auto (Primary Display)",
    menu_identify: "Identify Displays",
    menu_auto_protect: "Auto OLED Protection",
    menu_off: "Off",
    menu_minutes_suffix: "min",
    menu_indep_idle: "Sleep when target display alone is idle",
    menu_auto_wake: "Wake on activity",
    menu_panel_method: "Panel Off Method",
    menu_method_tizen: "Samsung Tizen Hardware Panel Off",
    menu_method_webos: "LG webOS Screen Off (Beta)",
    menu_method_blackout: "Instant Blackout (0 ms)",
    menu_options: "Options",
    menu_lock_cursor: "Keep cursor off sleeping display",
    menu_rescue_windows: "Move windows to safe display",
    menu_eco_60hz: "Drop to 60 Hz in Audio Mode",
    menu_hotkey_cfg: "Hotkey...",
    menu_startup: "Start with Windows",
    menu_language: "Language / Dil",
    menu_status: "Status...",
    menu_wizard: "Setup Wizard...",
    menu_exit: "Exit",

    tip_active: "Display On",
    tip_audio_only: "Audio-Only Mode",
    tip_oled_sleep: "OLED Protection Sleep",
    tip_auto_off: "Auto-Protect Off",

    st_state: "Status",
    st_display_on: "Display On",
    st_panel_off: "Panel Off",
    st_target_display: "Target Display",
    st_safe_display: "Safe Display",
    st_single_display: "Single display",
    st_method: "Method",
    st_auto_timer: "OLED Timer",
    st_media_guard: "Media Guard",
    st_media_active: "Active (Playback detected)",
    st_media_idle: "Idle",
    st_motion: "Screen Motion",
    st_tizen: "Tizen Link",
    st_webos: "LG webOS Link",
    st_audio: "Audio Output",
    st_hotkey: "Hotkey",
    st_startup_time: "Cold Start",
    st_not_paired: "Not paired",
    st_unreachable: "Unreachable",
    st_audio_default: "Active (Default)",
    st_audio_ready: "Active (Ready)",
    st_audio_missing: "Not found",

    wiz_title: "OLED Audio Guard — Setup Wizard",
    wiz_step_of: "Step",
    wiz_btn_back: "< Back",
    wiz_btn_next: "Next >",
    wiz_btn_finish: "Finish",
    wiz_btn_cancel: "Cancel",

    wiz_s1_head: "Welcome",
    wiz_s1_sub: "Choose your language",
    wiz_s1_desc: "Turns off your Tizen or OLED display panel while keeping audio active, manages multi-monitor windows cleanly, and protects against burn-in automatically.",
    wiz_s1_lang: "Display Language",

    wiz_s2_head: "Displays & Network Device",
    wiz_s2_sub: "Choose your target display, safe display, and Tizen link",
    wiz_s2_display: "Target Display (Panel to Turn Off)",
    wiz_s2_safe_display: "Safe Display (Window Rescue Target)",
    wiz_s2_identify: "Identify",
    wiz_s2_network: "Tizen / LG webOS Devices on Network (Optional)",
    wiz_s2_scan: "Scan Network",
    wiz_s2_scanning: "Scanning...",
    wiz_s2_manual_ip: "Device IP",
    wiz_s2_found_none: "No Tizen/webOS device found. Enter an IP manually or use Instant Blackout.",
    wiz_s2_found_fmt: "device(s) found. Select one below.",
    wiz_s2_hint: "Display and PC must share the same local network for hardware panel-off.",

    wiz_s3_head: "Smart Display Pairing",
    wiz_s3_sub: "Grant permission for Tizen or LG webOS hardware panel-off",
    wiz_s3_device: "Selected Device",
    wiz_s3_status_paired: "Paired — Permanent key saved",
    wiz_s3_status_unpaired: "Not paired yet",
    wiz_s3_status_no_ip: "No IP set — Instant Blackout works on any OLED display",
    wiz_s3_instruction: "Click Pair, then select Allow on your monitor/TV remote (for LG webOS, ensure LG Connect Apps is enabled in TV Network settings).",
    wiz_s3_pair_btn: "Pair Device",
    wiz_s3_pairing: "Waiting for approval on display (press Allow on remote)...",
    wiz_s3_pair_ok: "Pairing complete. Key saved.",
    wiz_s3_pair_denied: "Permission denied. Please try again.",
    wiz_s3_pair_timeout: "Timed out. Ensure the display is awake and retry.",
    wiz_s3_pair_err: "Connection failed. Check IP, protocol, and network.",
    wiz_s3_test_btn: "Test Panel Off",
    wiz_s3_testing: "Turning panel off for 2 seconds...",
    wiz_s3_test_ok: "Test passed — Hardware panel control is ready.",
    wiz_s3_skip_tizen: "Skip network control (Instant Blackout — compatible with all OLEDs)",

    wiz_s4_head: "Initial Preferences",
    wiz_s4_sub: "Configure protection and multi-monitor behavior",
    wiz_s4_method: "Panel Off Method",
    wiz_s4_idle: "Auto OLED Protection Timeout",
    wiz_s4_ready: "Click Finish to save your settings and keep the app running in the system tray.",

    hk_dlg_title: "OLED Audio Guard — Hotkey",
    hk_dlg_head: "Set Global Hotkey",
    hk_prompt: "Press any key combination (e.g. Ctrl + Shift + O or Alt + F9).",
    hk_conflict: "This shortcut is already in use by another app. Try a different combination.",
    hk_need_mod: "Include at least one modifier key (Ctrl, Alt, Shift, or Win) for letter/number keys.",
    hk_none: "Disabled",
    hk_btn_reset: "Default",
    hk_btn_clear: "Disable",
    hk_btn_save: "Save",
    hk_status_conflict: "Conflict — change in Options",

    rsn_started: "Ready",
    rsn_woke_user: "Woken up",
    rsn_woke_remote: "Woken via remote",
    rsn_woke_afk: "User returned",
    rsn_woke_cursor: "Cursor entered target display",
    rsn_auto_off: "Auto-protection off",
    rsn_cursor_on: "Cursor on target display",
    rsn_focus_on: "Focused window on target display",
    rsn_pc_active: "System active",
    rsn_fullscreen: "Fullscreen media",
    rsn_playback: "Media playing",
    rsn_motion: "Screen motion detected",
    rsn_passive: "Idle",
};

pub fn tr(lang: Lang) -> &'static Strings {
    match lang {
        Lang::Tr => &TR,
        Lang::En => &EN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lang_parse_and_strings() {
        assert_eq!(Lang::from_code("tr"), Some(Lang::Tr));
        assert_eq!(Lang::from_code("EN-US"), Some(Lang::En));
        assert_eq!(Lang::from_code("xx"), None);
        assert_eq!(tr(Lang::Tr).menu_exit, "Çıkış");
        assert_eq!(tr(Lang::En).menu_exit, "Exit");
    }
}

