use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WinHttpSetTimeouts, WinHttpWebSocketClose, WinHttpWebSocketCompleteUpgrade,
    WinHttpWebSocketReceive, WinHttpWebSocketSend, SECURITY_FLAG_IGNORE_CERT_CN_INVALID,
    SECURITY_FLAG_IGNORE_CERT_DATE_INVALID, SECURITY_FLAG_IGNORE_UNKNOWN_CA,
    WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_SECURITY_FLAGS,
    WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, WINHTTP_WEB_SOCKET_SUCCESS_CLOSE_STATUS,
    WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE,
};

use crate::config::{extract_json_str, to_wide, TizenConfig};

#[derive(Debug, Clone)]
pub struct TizenDeviceInfo {
    pub ip: String,
    pub name: String,
    pub model: String,
    #[allow(dead_code)]
    pub mac: String,
    pub power_state: String,
    #[allow(dead_code)]
    pub token_auth: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairError {
    Denied,
    Timeout,
    ConnectionFailed,
    Cancelled,
}

struct WinHttpHandle(*mut c_void);

impl WinHttpHandle {
    fn new(h: *mut c_void) -> Option<Self> {
        if h.is_null() {
            None
        } else {
            Some(Self(h))
        }
    }
    fn raw(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i] as u32;
        let b1 = if i + 1 < input.len() { input[i + 1] as u32 } else { 0 };
        let b2 = if i + 2 < input.len() { input[i + 2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if i + 1 < input.len() {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if i + 2 < input.len() {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
        i += 3;
    }
    out
}

/// Probes `http://<ip>:8001/api/v2/` to verify a Samsung Tizen display and retrieve metadata.
pub fn probe_device(ip: &str, timeout_ms: i32) -> Option<TizenDeviceInfo> {
    let ip = ip.trim();
    if ip.is_empty() {
        return None;
    }
    unsafe {
        let ua = to_wide("SamsungOLEDAudioGuard/5.0");
        let session = WinHttpHandle::new(WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.raw(), timeout_ms, timeout_ms, timeout_ms, timeout_ms);

        let host = to_wide(ip);
        let conn = WinHttpHandle::new(WinHttpConnect(session.raw(), host.as_ptr(), 8001, 0))?;

        let verb = to_wide("GET");
        let path = to_wide("/api/v2/");
        let req = WinHttpHandle::new(WinHttpOpenRequest(
            conn.raw(),
            verb.as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            0,
        ))?;

        if WinHttpSendRequest(req.raw(), null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.raw(), null_mut()) == 0
        {
            return None;
        }

        let mut body = Vec::with_capacity(2048);
        let mut buf = [0u8; 2048];
        loop {
            let mut avail = 0u32;
            if WinHttpQueryDataAvailable(req.raw(), &mut avail) == 0 || avail == 0 {
                break;
            }
            let to_read = (avail as usize).min(buf.len()) as u32;
            let mut read = 0u32;
            if WinHttpReadData(req.raw(), buf.as_mut_ptr() as *mut c_void, to_read, &mut read) == 0
                || read == 0
            {
                break;
            }
            body.extend_from_slice(&buf[..read as usize]);
            if body.len() > 32768 {
                break;
            }
        }

        let txt = String::from_utf8_lossy(&body);
        if !txt.contains("device") && !txt.contains("modelName") && !txt.contains("PowerState") {
            return None;
        }
        let name = extract_json_str(&txt, "name")
            .replace("&quot;", "\"")
            .replace("&amp;", "&")
            .replace("&#39;", "'");
        let model = extract_json_str(&txt, "modelName");
        let mac = extract_json_str(&txt, "wifiMac");
        let power_state = extract_json_str(&txt, "PowerState");
        let token_auth = extract_json_str(&txt, "TokenAuthSupport").eq_ignore_ascii_case("true");
        Some(TizenDeviceInfo {
            ip: ip.to_string(),
            name: if name.is_empty() { model.clone() } else { name },
            model,
            mac,
            power_state: if power_state.is_empty() {
                "unknown".to_string()
            } else {
                power_state
            },
            token_auth,
        })
    }
}

/// Queries Samsung Tizen local API v2 `PowerState` (`on`, `pictureoff`, `standby`, or empty if unreachable).
pub fn get_power_state(cfg: &TizenConfig) -> Option<String> {
    if cfg.ip.is_empty() {
        return None;
    }
    probe_device(&cfg.ip, 1400).map(|d| d.power_state)
}

/// Initiates interactive Samsung Tizen TLS pairing (`wss://<ip>:8002` without token).
/// The monitor displays an Allow/Deny popup; when user clicks Allow on remote, Tizen sends back the permanent token.
pub fn pair_device(
    ip: &str,
    app_name: &str,
    cancel: &AtomicBool,
) -> Result<TizenConfig, PairError> {
    let ip = ip.trim();
    if ip.is_empty() {
        return Err(PairError::ConnectionFailed);
    }
    let meta = probe_device(ip, 2000);
    if cancel.load(Ordering::Relaxed) {
        return Err(PairError::Cancelled);
    }

    unsafe {
        let ua = to_wide("SamsungOLEDAudioGuard/5.0");
        let session = WinHttpHandle::new(WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            null(),
            null(),
            0,
        ))
        .ok_or(PairError::ConnectionFailed)?;
        // 45s receive timeout so user has ample time to approve on Samsung remote
        WinHttpSetTimeouts(session.raw(), 3000, 4000, 4000, 45_000);

        let host = to_wide(ip);
        let conn = WinHttpHandle::new(WinHttpConnect(session.raw(), host.as_ptr(), 8002, 0))
            .ok_or(PairError::ConnectionFailed)?;

        let name_b64 = base64_encode(app_name.as_bytes());
        let path_str = format!("/api/v2/channels/samsung.remote.control?name={}", name_b64);
        let verb = to_wide("GET");
        let path_w = to_wide(&path_str);

        let req = WinHttpHandle::new(WinHttpOpenRequest(
            conn.raw(),
            verb.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))
        .ok_or(PairError::ConnectionFailed)?;

        let sec_flags: u32 = SECURITY_FLAG_IGNORE_UNKNOWN_CA
            | SECURITY_FLAG_IGNORE_CERT_CN_INVALID
            | SECURITY_FLAG_IGNORE_CERT_DATE_INVALID;
        WinHttpSetOption(
            req.raw(),
            WINHTTP_OPTION_SECURITY_FLAGS,
            &sec_flags as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        );

        if WinHttpSetOption(
            req.raw(),
            WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET,
            null(),
            0,
        ) == 0
        {
            return Err(PairError::ConnectionFailed);
        }

        if WinHttpSendRequest(req.raw(), null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.raw(), null_mut()) == 0
        {
            return Err(PairError::ConnectionFailed);
        }

        let ws = WinHttpHandle::new(WinHttpWebSocketCompleteUpgrade(req.raw(), 0))
            .ok_or(PairError::ConnectionFailed)?;
        drop(req);

        // Read frames until ms.channel.connect (approved) or unauthorized/timeout
        let mut rbuf = [0u8; 8192];
        for _ in 0..8 {
            if cancel.load(Ordering::Relaxed) {
                return Err(PairError::Cancelled);
            }
            let mut read_bytes = 0u32;
            let mut buf_type = 0i32;
            let rc = WinHttpWebSocketReceive(
                ws.raw(),
                rbuf.as_mut_ptr() as *mut c_void,
                rbuf.len() as u32,
                &mut read_bytes,
                &mut buf_type,
            );
            if rc != 0 {
                // 12002 = ERROR_WINHTTP_TIMEOUT
                return Err(if rc == 12002 {
                    PairError::Timeout
                } else {
                    PairError::ConnectionFailed
                });
            }
            let msg = String::from_utf8_lossy(&rbuf[..read_bytes as usize]);
            if msg.contains("ms.channel.unauthorized") {
                return Err(PairError::Denied);
            }
            if msg.contains("ms.channel.timeOut") {
                return Err(PairError::Timeout);
            }
            if msg.contains("ms.channel.connect") {
                let token = extract_json_str(&msg, "token");
                let _ = WinHttpWebSocketClose(
                    ws.raw(),
                    WINHTTP_WEB_SOCKET_SUCCESS_CLOSE_STATUS as u16,
                    null(),
                    0,
                );
                let (dname, mname) = match meta {
                    Some(m) => (m.name, m.model),
                    None => (String::new(), String::new()),
                };
                return Ok(TizenConfig {
                    ip: ip.to_string(),
                    token: if token.is_empty() {
                        "NO_TOKEN_REQUIRED".to_string()
                    } else {
                        token
                    },
                    app_name: app_name.to_string(),
                    device_name: dname,
                    model_name: mname,
                });
            }
        }
        Err(PairError::Timeout)
    }
}

/// Sends a Samsung Tizen remote key (`KEY_PICTURE_OFF`, `KEY_EXIT`, etc.) over native WinHTTP TLS WebSocket (`wss://<ip>:8002`).
pub fn send_key(cfg: &TizenConfig, key_code: &str) -> Result<String, String> {
    if !cfg.is_configured() {
        return Err("Not paired".to_string());
    }

    unsafe {
        let ua = to_wide("SamsungOLEDAudioGuard/5.0");
        let session = WinHttpHandle::new(WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            null(),
            null(),
            0,
        ))
        .ok_or_else(|| "WinHttpOpen failed".to_string())?;
        WinHttpSetTimeouts(session.raw(), 2000, 2500, 2500, 3000);

        let host = to_wide(&cfg.ip);
        let conn = WinHttpHandle::new(WinHttpConnect(session.raw(), host.as_ptr(), 8002, 0))
            .ok_or_else(|| "WinHttpConnect failed".to_string())?;

        let name_b64 = base64_encode(cfg.app_name.as_bytes());
        let path_str = if cfg.token == "NO_TOKEN_REQUIRED" {
            format!("/api/v2/channels/samsung.remote.control?name={}", name_b64)
        } else {
            format!(
                "/api/v2/channels/samsung.remote.control?name={}&token={}",
                name_b64, cfg.token
            )
        };
        let verb = to_wide("GET");
        let path_w = to_wide(&path_str);

        let req = WinHttpHandle::new(WinHttpOpenRequest(
            conn.raw(),
            verb.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))
        .ok_or_else(|| "WinHttpOpenRequest failed".to_string())?;

        let sec_flags: u32 = SECURITY_FLAG_IGNORE_UNKNOWN_CA
            | SECURITY_FLAG_IGNORE_CERT_CN_INVALID
            | SECURITY_FLAG_IGNORE_CERT_DATE_INVALID;
        WinHttpSetOption(
            req.raw(),
            WINHTTP_OPTION_SECURITY_FLAGS,
            &sec_flags as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        );

        if WinHttpSetOption(
            req.raw(),
            WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET,
            null(),
            0,
        ) == 0
        {
            return Err("WS upgrade option failed".to_string());
        }

        if WinHttpSendRequest(req.raw(), null(), 0, null(), 0, 0, 0) == 0 {
            return Err("Tizen connect failed".to_string());
        }
        if WinHttpReceiveResponse(req.raw(), null_mut()) == 0 {
            return Err("Tizen no response".to_string());
        }

        let ws = WinHttpHandle::new(WinHttpWebSocketCompleteUpgrade(req.raw(), 0))
            .ok_or_else(|| "WS upgrade rejected".to_string())?;
        drop(req);

        let mut rbuf = [0u8; 4096];
        let mut read_bytes = 0u32;
        let mut buf_type = 0i32;
        let rc = WinHttpWebSocketReceive(
            ws.raw(),
            rbuf.as_mut_ptr() as *mut c_void,
            rbuf.len() as u32,
            &mut read_bytes,
            &mut buf_type,
        );
        if rc != 0 {
            return Err(format!("Handshake error ({})", rc));
        }
        let connect_msg = String::from_utf8_lossy(&rbuf[..read_bytes as usize]);
        if !connect_msg.contains("ms.channel.connect") {
            return Err("Unauthorized".to_string());
        }

        let payload = format!(
            "{{\"method\":\"ms.remote.control\",\"params\":{{\"Cmd\":\"Click\",\"DataOfCmd\":\"{}\",\"Option\":\"false\",\"TypeOfRemote\":\"SendRemoteKey\"}}}}",
            key_code
        );
        let send_rc = WinHttpWebSocketSend(
            ws.raw(),
            WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE,
            payload.as_ptr() as *const c_void,
            payload.len() as u32,
        );
        if send_rc != 0 {
            return Err(format!("Send failed ({})", send_rc));
        }

        std::thread::sleep(Duration::from_millis(450));
        let _ = WinHttpWebSocketClose(
            ws.raw(),
            WINHTTP_WEB_SOCKET_SUCCESS_CLOSE_STATUS as u16,
            null(),
            0,
        );
        Ok(format!("OK ({})", key_code))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_base64() {
        assert_eq!(base64_encode(b"G80SD PC Control"), "RzgwU0QgUEMgQ29udHJvbA==");
        assert_eq!(base64_encode(b"a"), "YQ==");
        assert_eq!(base64_encode(b"ab"), "YWI=");
        assert_eq!(base64_encode(b"abc"), "YWJj");
    }
}
