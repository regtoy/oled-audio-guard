use std::collections::BTreeSet;
use std::ffi::c_void;
use std::mem::zeroed;
use std::ptr::null_mut;
use std::thread;

use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};

use crate::config::to_wide;
use crate::tizen::probe_device;
use crate::webos;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartDeviceKind {
    Tizen,
    WebOs,
}

#[derive(Debug, Clone)]
pub struct DiscoveredDevice {
    pub kind: SmartDeviceKind,
    pub ip: String,
    pub name: String,
    pub model: String,
    pub power_state: String,
}

#[link(name = "oleaut32")]
extern "system" {
    fn SysAllocString(psz: *const u16) -> *mut u16;
    fn SysFreeString(bstr: *mut u16);
    fn SysStringLen(bstr: *mut u16) -> u32;
    fn VariantClear(pvarg: *mut RawVariant) -> HRESULT;
}

#[link(name = "iphlpapi")]
extern "system" {
    fn GetIpNetTable(p_ip_net_table: *mut u8, pdw_size: *mut u32, b_order: i32) -> u32;
}

// Verified directly from Windows SDK 10.0.19041.0 um\upnp.h & um\oaidl.h
const CLSID_UPNP_DEVICE_FINDER: GUID = GUID::from_u128(0xe2085f28_feb7_404a_b8e7_e659bdeaaa02);
const IID_IUPNP_DEVICE_FINDER: GUID = GUID::from_u128(0xadda3d55_6f72_4319_bff9_18600a539b10);
const IID_IENUM_VARIANT: GUID = GUID::from_u128(0x00020404_0000_0000_c000_000000000046);
const IID_IUPNP_DEVICE_DOC_ACCESS: GUID = GUID::from_u128(0xe7772804_3287_418e_9072_cf2b47238981);

#[repr(C)]
struct MibIpNetRow {
    dw_index: u32,
    dw_phys_addr_len: u32,
    b_phys_addr: [u8; 8],
    dw_addr: u32,
    dw_type: u32, // 3 = MIB_IPNET_TYPE_DYNAMIC, 4 = MIB_IPNET_TYPE_STATIC
}

#[repr(C)]
struct IUnknownVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IDispatchVtbl {
    base: IUnknownVtbl,
    get_type_info_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    get_type_info: unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> HRESULT,
    get_ids_of_names: unsafe extern "system" fn(
        *mut c_void,
        *const GUID,
        *mut *mut u16,
        u32,
        u32,
        *mut i32,
    ) -> HRESULT,
    invoke: unsafe extern "system" fn(
        *mut c_void,
        i32,
        *const GUID,
        u32,
        u16,
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *mut u32,
    ) -> HRESULT,
}

#[repr(C)]
struct IUPnPDeviceFinderVtbl {
    base: IDispatchVtbl,
    find_by_type:
        unsafe extern "system" fn(*mut c_void, *mut u16, u32, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IUPnPDevicesVtbl {
    base: IDispatchVtbl,
    get_count: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    get_new_enum: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IEnumVariantVtbl {
    base: IUnknownVtbl,
    next: unsafe extern "system" fn(*mut c_void, u32, *mut RawVariant, *mut u32) -> HRESULT,
}

#[repr(C)]
struct IUPnPDeviceDocumentAccessVtbl {
    base: IUnknownVtbl,
    get_document_url: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
}

#[repr(C)]
struct RawVariant {
    vt: u16,
    r1: u16,
    r2: u16,
    r3: u16,
    ptr: *mut c_void,
    ptr2: *mut c_void,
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

struct Bstr(*mut u16);

impl Bstr {
    fn from_str(s: &str) -> Self {
        let w = to_wide(s);
        unsafe { Self(SysAllocString(w.as_ptr())) }
    }
}

impl Drop for Bstr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                SysFreeString(self.0);
            }
        }
    }
}

/// Extracts a private/LAN IPv4 address from a UPnP document URL like `http://192.168.1.50:7678/nservice/`.
pub fn extract_ipv4_from_url(url: &str) -> Option<String> {
    let after_scheme = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let authority = after_scheme.split('/').next().unwrap_or("");
    let host = authority.split(':').next().unwrap_or("").trim();
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() == 4 {
        if let (Ok(a), Ok(b), Ok(c), Ok(d)) = (
            parts[0].parse::<u8>(),
            parts[1].parse::<u8>(),
            parts[2].parse::<u8>(),
            parts[3].parse::<u8>(),
        ) {
            if is_private_lan_ipv4(a, b, c, d) {
                return Some(host.to_string());
            }
        }
    }
    None
}

fn is_private_lan_ipv4(a: u8, b: u8, _c: u8, d: u8) -> bool {
    if d == 0 || d == 255 {
        return false;
    }
    (a == 192 && b == 168) || a == 10 || (a == 172 && (16..=31).contains(&b))
}

/// Reads active private-LAN IPv4 neighbors from the Windows ARP table (< 1 ms, zero admin).
fn collect_arp_lan_ips(out_ips: &mut BTreeSet<String>) {
    unsafe {
        let mut size = 0u32;
        GetIpNetTable(null_mut(), &mut size, 0);
        if size < 4 || size > 4 * 1024 * 1024 {
            return;
        }
        let mut buf = vec![0u8; size as usize];
        if GetIpNetTable(buf.as_mut_ptr(), &mut size, 0) != 0 {
            return;
        }
        let count = u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
        let row_size = std::mem::size_of::<MibIpNetRow>();
        let max_rows = (buf.len().saturating_sub(4)) / row_size;
        let rows_ptr = buf.as_ptr().add(4) as *const MibIpNetRow;

        for i in 0..count.min(max_rows) {
            let row = &*rows_ptr.add(i);
            // Only dynamic (3) or static (4) reachable neighbors
            if row.dw_type != 3 && row.dw_type != 4 {
                continue;
            }
            let bytes = row.dw_addr.to_ne_bytes();
            if is_private_lan_ipv4(bytes[0], bytes[1], bytes[2], bytes[3]) {
                out_ips.insert(format!(
                    "{}.{}.{}.{}",
                    bytes[0], bytes[1], bytes[2], bytes[3]
                ));
            }
        }
    }
}

fn collect_upnp_rootdevice_ips(out_ips: &mut BTreeSet<String>) {
    unsafe {
        let co_hr = CoInitializeEx(null_mut(), COINIT_MULTITHREADED as u32);
        let must_uninit = co_hr == 0 || co_hr == 1;

        let mut finder_raw: *mut c_void = null_mut();
        if CoCreateInstance(
            &CLSID_UPNP_DEVICE_FINDER,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_IUPNP_DEVICE_FINDER,
            &mut finder_raw,
        ) == 0
            && !finder_raw.is_null()
        {
            let finder = ComPtr(finder_raw);
            let f_vtbl = *(finder.0 as *const *const IUPnPDeviceFinderVtbl);
            let bstr_uri = Bstr::from_str("upnp:rootdevice");
            if !bstr_uri.0.is_null() {
                let mut devs_raw: *mut c_void = null_mut();
                if ((*f_vtbl).find_by_type)(finder.0, bstr_uri.0, 0, &mut devs_raw) == 0
                    && !devs_raw.is_null()
                {
                    let devs = ComPtr(devs_raw);
                    let d_vtbl = *(devs.0 as *const *const IUPnPDevicesVtbl);

                    let mut unk_enum_raw: *mut c_void = null_mut();
                    if ((*d_vtbl).get_new_enum)(devs.0, &mut unk_enum_raw) == 0
                        && !unk_enum_raw.is_null()
                    {
                        let unk_enum = ComPtr(unk_enum_raw);
                        let unk_vtbl = *(unk_enum.0 as *const *const IUnknownVtbl);

                        let mut enum_raw: *mut c_void = null_mut();
                        if ((*unk_vtbl).query_interface)(
                            unk_enum.0,
                            &IID_IENUM_VARIANT,
                            &mut enum_raw,
                        ) == 0
                            && !enum_raw.is_null()
                        {
                            let ev = ComPtr(enum_raw);
                            let ev_vtbl = *(ev.0 as *const *const IEnumVariantVtbl);
                            loop {
                                let mut var: RawVariant = zeroed();
                                let mut fetched = 0u32;
                                if ((*ev_vtbl).next)(ev.0, 1, &mut var, &mut fetched) != 0
                                    || fetched == 0
                                {
                                    VariantClear(&mut var);
                                    break;
                                }
                                if (var.vt == 9 || var.vt == 13) && !var.ptr.is_null() {
                                    let item_vtbl = *(var.ptr as *const *const IUnknownVtbl);
                                    let mut doc_raw: *mut c_void = null_mut();
                                    if ((*item_vtbl).query_interface)(
                                        var.ptr,
                                        &IID_IUPNP_DEVICE_DOC_ACCESS,
                                        &mut doc_raw,
                                    ) == 0
                                        && !doc_raw.is_null()
                                    {
                                        let doc = ComPtr(doc_raw);
                                        let doc_vtbl =
                                            *(doc.0 as *const *const IUPnPDeviceDocumentAccessVtbl);
                                        let mut url_bstr: *mut u16 = null_mut();
                                        if ((*doc_vtbl).get_document_url)(doc.0, &mut url_bstr) == 0
                                            && !url_bstr.is_null()
                                        {
                                            let len = SysStringLen(url_bstr) as usize;
                                            let url = String::from_utf16_lossy(
                                                std::slice::from_raw_parts(url_bstr, len),
                                            );
                                            SysFreeString(url_bstr);
                                            if let Some(ip) = extract_ipv4_from_url(&url) {
                                                out_ips.insert(ip);
                                            }
                                        }
                                    }
                                }
                                VariantClear(&mut var);
                            }
                        }
                    }
                }
            }
        }

        if must_uninit {
            CoUninitialize();
        }
    }
}

fn probe_one(ip: &str, timeout_ms: i32) -> Option<DiscoveredDevice> {
    if let Some(d) = probe_device(ip, timeout_ms) {
        return Some(DiscoveredDevice {
            kind: SmartDeviceKind::Tizen,
            ip: d.ip,
            name: d.name,
            model: d.model,
            power_state: d.power_state,
        });
    }
    webos::probe_device(ip, timeout_ms).map(|_| DiscoveredDevice {
        kind: SmartDeviceKind::WebOs,
        ip: ip.to_string(),
        name: "LG webOS".to_string(),
        model: String::new(),
        power_state: "webOS".to_string(),
    })
}

fn probe_candidates_parallel(ips: BTreeSet<String>, timeout_ms: i32) -> Vec<DiscoveredDevice> {
    // Cap concurrent probe threads to keep resource usage tiny on large subnets
    let list: Vec<String> = ips.into_iter().take(48).collect();
    let handles: Vec<_> = list
        .into_iter()
        .map(|ip| thread::spawn(move || probe_one(&ip, timeout_ms)))
        .collect();

    let mut found = Vec::new();
    for h in handles {
        if let Ok(Some(dev)) = h.join() {
            found.push(dev);
        }
    }
    found.sort_by(|a, b| a.ip.cmp(&b.ip));
    found
}

/// Two-tier LAN discovery for both Samsung Tizen (`:8001/api/v2/`) and LG webOS SSAP (`:3001` TLS / `:3000` WS):
/// 1. Sub-second native Windows ARP neighbor table + parallel Tizen & webOS probe (~0.5–0.8s).
/// 2. If `include_upnp_always` is true or fast pass finds 0 devices, runs Windows Native UPnP COM (`upnp:rootdevice`).
pub fn discover_smart_displays(
    extra_hint_ip: Option<&str>,
    include_upnp_always: bool,
) -> Vec<DiscoveredDevice> {
    let mut fast_ips = BTreeSet::new();
    if let Some(ip) = extra_hint_ip {
        let trimmed = ip.trim();
        if !trimmed.is_empty() {
            fast_ips.insert(trimmed.to_string());
        }
    }
    collect_arp_lan_ips(&mut fast_ips);

    let mut found = probe_candidates_parallel(fast_ips.clone(), 700);
    if !found.is_empty() && !include_upnp_always {
        return found;
    }

    // Fallback / deep scan: Windows Native UPnP COM rootdevice discovery
    let mut upnp_ips = BTreeSet::new();
    collect_upnp_rootdevice_ips(&mut upnp_ips);
    let new_ips: BTreeSet<String> = upnp_ips.difference(&fast_ips).cloned().collect();
    if !new_ips.is_empty() {
        found.extend(probe_candidates_parallel(new_ips, 900));
        found.sort_by(|a, b| a.ip.cmp(&b.ip));
        found.dedup_by(|a, b| a.ip == b.ip);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_ipv4_from_url() {
        assert_eq!(
            extract_ipv4_from_url("http://192.168.1.50:7678/nservice/"),
            Some("192.168.1.50".to_string())
        );
        assert_eq!(
            extract_ipv4_from_url("http://10.0.0.25:9197/dmr"),
            Some("10.0.0.25".to_string())
        );
        assert_eq!(extract_ipv4_from_url("http://127.0.0.1:8080/test"), None);
        assert_eq!(extract_ipv4_from_url("http://[::1]:8001/"), None);
    }
}
