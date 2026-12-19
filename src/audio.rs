use std::ffi::c_void;
use std::mem::zeroed;
use std::ptr::null_mut;
use windows_sys::core::{GUID, HRESULT, PWSTR};
use windows_sys::Win32::Media::Audio::{eConsole, eRender, DEVICE_STATE_ACTIVE};
use windows_sys::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};
use windows_sys::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

use crate::i18n::{tr, Lang};

#[link(name = "ole32")]
extern "system" {
    fn PropVariantClear(pvar: *mut RawPropVariant) -> HRESULT;
}

const CLSID_MM_DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xbcde0395_e52f_467c_8e3d_c4579291692e);
const IID_IMM_DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xa95664d2_9614_4f35_a746_de8db63617e6);
const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

#[repr(C)]
struct IUnknownVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IMMDeviceEnumeratorVtbl {
    base: IUnknownVtbl,
    enum_audio_endpoints:
        unsafe extern "system" fn(*mut c_void, i32, u32, *mut *mut c_void) -> HRESULT,
    get_default_audio_endpoint:
        unsafe extern "system" fn(*mut c_void, i32, i32, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IMMDeviceCollectionVtbl {
    base: IUnknownVtbl,
    get_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    item: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IMMDeviceVtbl {
    base: IUnknownVtbl,
    activate: unsafe extern "system" fn(
        *mut c_void,
        *const GUID,
        u32,
        *mut c_void,
        *mut *mut c_void,
    ) -> HRESULT,
    open_property_store: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
    get_id: unsafe extern "system" fn(*mut c_void, *mut PWSTR) -> HRESULT,
    get_state: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
}

#[repr(C)]
struct RawPropVariant {
    vt: u16,
    r1: u16,
    r2: u16,
    r3: u16,
    ptr: *mut c_void,
    ptr2: *mut c_void,
}

#[repr(C)]
struct IPropertyStoreVtbl {
    base: IUnknownVtbl,
    get_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    get_at: unsafe extern "system" fn(*mut c_void, u32, *mut PROPERTYKEY) -> HRESULT,
    get_value:
        unsafe extern "system" fn(*mut c_void, *const PROPERTYKEY, *mut RawPropVariant) -> HRESULT,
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

unsafe fn pwstr_to_string(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *p.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
}

unsafe fn get_device_id(dev: *mut c_void) -> String {
    let vtbl = *(dev as *const *const IMMDeviceVtbl);
    let mut id_ptr: PWSTR = null_mut();
    if ((*vtbl).get_id)(dev, &mut id_ptr) != 0 || id_ptr.is_null() {
        return String::new();
    }
    let s = pwstr_to_string(id_ptr);
    CoTaskMemFree(id_ptr as *const c_void);
    s
}

unsafe fn get_device_friendly_name(dev: *mut c_void) -> String {
    let vtbl = *(dev as *const *const IMMDeviceVtbl);
    let mut ps_raw: *mut c_void = null_mut();
    if ((*vtbl).open_property_store)(dev, 0, &mut ps_raw) != 0 || ps_raw.is_null() {
        return String::new();
    }
    let ps = ComPtr(ps_raw);
    let ps_vtbl = *(ps.0 as *const *const IPropertyStoreVtbl);
    let mut pv: RawPropVariant = zeroed();
    let hr = ((*ps_vtbl).get_value)(ps.0, &PKEY_DEVICE_FRIENDLY_NAME, &mut pv);
    let name = if hr == 0 && pv.vt == 31 && !pv.ptr.is_null() {
        pwstr_to_string(pv.ptr as PWSTR)
    } else {
        String::new()
    };
    PropVariantClear(&mut pv);
    name
}

/// Brand-agnostic display audio scorer: prefers exact model token matches for the selected display,
/// then any active DisplayPort/HDMI GPU audio endpoint.
fn audio_match_score(endpoint_name: &str, display_name: &str, is_default: bool) -> i32 {
    let ep_up = endpoint_name.to_ascii_uppercase();
    let mut score = 0;

    for tok in display_name.split(|c: char| !c.is_alphanumeric()) {
        let t = tok.to_ascii_uppercase();
        if t.len() >= 3 && !matches!(t.as_str(), "THE" | "MONITOR" | "DISPLAY" | "HDR" | "SERIES") {
            if ep_up.contains(&t) {
                score += 60;
            }
        }
    }

    if ep_up.contains("NVIDIA HIGH DEFINITION")
        || ep_up.contains("AMD HIGH DEFINITION")
        || ep_up.contains("INTEL(R) DISPLAY AUDIO")
        || ep_up.contains("HDMI")
        || ep_up.contains("DISPLAYPORT")
    {
        score += 10;
    }

    if score > 0 && is_default {
        score += 20;
    }
    score
}

/// Checks CoreAudio render endpoints matching the selected target monitor cleanly with RAII COM guards.
pub fn get_target_audio_status(display_name: &str, lang: Lang) -> String {
    let s = tr(lang);
    unsafe {
        let co_hr = CoInitializeEx(null_mut(), COINIT_MULTITHREADED as u32);
        let must_uninit = co_hr == 0 || co_hr == 1;

        let result = (|| -> String {
            let mut en_raw: *mut c_void = null_mut();
            let hr = CoCreateInstance(
                &CLSID_MM_DEVICE_ENUMERATOR,
                null_mut(),
                CLSCTX_ALL,
                &IID_IMM_DEVICE_ENUMERATOR,
                &mut en_raw,
            );
            if hr != 0 || en_raw.is_null() {
                return s.st_audio_missing.to_string();
            }
            let en = ComPtr(en_raw);
            let en_vtbl = *(en.0 as *const *const IMMDeviceEnumeratorVtbl);

            let mut def_id = String::new();
            let mut def_raw: *mut c_void = null_mut();
            if ((*en_vtbl).get_default_audio_endpoint)(en.0, eRender, eConsole, &mut def_raw) == 0
                && !def_raw.is_null()
            {
                let def = ComPtr(def_raw);
                def_id = get_device_id(def.0);
            }

            let mut col_raw: *mut c_void = null_mut();
            if ((*en_vtbl).enum_audio_endpoints)(en.0, eRender, DEVICE_STATE_ACTIVE, &mut col_raw)
                != 0
                || col_raw.is_null()
            {
                return s.st_audio_missing.to_string();
            }
            let col = ComPtr(col_raw);
            let col_vtbl = *(col.0 as *const *const IMMDeviceCollectionVtbl);

            let mut count = 0u32;
            if ((*col_vtbl).get_count)(col.0, &mut count) != 0 {
                return s.st_audio_missing.to_string();
            }

            let mut best: Option<(i32, String, bool)> = None;
            for i in 0..count {
                let mut dev_raw: *mut c_void = null_mut();
                if ((*col_vtbl).item)(col.0, i, &mut dev_raw) != 0 || dev_raw.is_null() {
                    continue;
                }
                let dev = ComPtr(dev_raw);
                let name = get_device_friendly_name(dev.0);
                let is_def = get_device_id(dev.0) == def_id;
                let sc = audio_match_score(&name, display_name, is_def);
                if sc > 0 {
                    match &best {
                        Some((best_sc, _, _)) if sc <= *best_sc => {}
                        _ => best = Some((sc, name, is_def)),
                    }
                }
            }
            if let Some((_, name, is_def)) = best {
                return format!(
                    "{} — {}",
                    name,
                    if is_def { s.st_audio_default } else { s.st_audio_ready }
                );
            }
            s.st_audio_missing.to_string()
        })();

        if must_uninit {
            CoUninitialize();
        }
        result
    }
}
