use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts, WinHttpWebSocketClose,
    WinHttpWebSocketCompleteUpgrade, WinHttpWebSocketReceive, WinHttpWebSocketSend,
    SECURITY_FLAG_IGNORE_CERT_CN_INVALID, SECURITY_FLAG_IGNORE_CERT_DATE_INVALID,
    SECURITY_FLAG_IGNORE_UNKNOWN_CA, WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_SECURITY_FLAGS, WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET,
    WINHTTP_WEB_SOCKET_SUCCESS_CLOSE_STATUS, WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE,
};

use crate::config::{extract_json_str, to_wide, WebOsConfig};
use crate::tizen::PairError;

pub const WEBOS_PORT_TLS: u16 = 3001;
pub const WEBOS_PORT_PLAIN: u16 = 3000;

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

struct WebOsSocket {
    _session: WinHttpHandle,
    _conn: WinHttpHandle,
    ws: WinHttpHandle,
    port: u16,
}

impl WebOsSocket {
    fn connect_on_port(ip: &str, port: u16, connect_ms: i32, recv_ms: i32) -> Option<Self> {
        let secure = port == WEBOS_PORT_TLS;
        unsafe {
            let ua = to_wide("OLEDAudioGuard/5.3");
            let session = WinHttpHandle::new(WinHttpOpen(
                ua.as_ptr(),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                null(),
                null(),
                0,
            ))?;
            WinHttpSetTimeouts(session.raw(), connect_ms, connect_ms, 3000, recv_ms);

            let host = to_wide(ip);
            let conn = WinHttpHandle::new(WinHttpConnect(session.raw(), host.as_ptr(), port, 0))?;

            let verb = to_wide("GET");
            let path = to_wide("/");
            let flags = if secure { WINHTTP_FLAG_SECURE } else { 0 };
            let req = WinHttpHandle::new(WinHttpOpenRequest(
                conn.raw(),
                verb.as_ptr(),
                path.as_ptr(),
                null(),
                null(),
                null(),
                flags,
            ))?;

            if secure {
                // LG webOS TVs serve a device-local self-signed certificate on LAN port 3001
                // with no public CA chain or IP SAN; ignore cert chain/CN errors on local LAN only.
                let sec_flags: u32 = SECURITY_FLAG_IGNORE_UNKNOWN_CA
                    | SECURITY_FLAG_IGNORE_CERT_CN_INVALID
                    | SECURITY_FLAG_IGNORE_CERT_DATE_INVALID;
                WinHttpSetOption(
                    req.raw(),
                    WINHTTP_OPTION_SECURITY_FLAGS,
                    &sec_flags as *const u32 as *const c_void,
                    size_of::<u32>() as u32,
                );
            }

            if WinHttpSetOption(
                req.raw(),
                WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET,
                null(),
                0,
            ) == 0
            {
                return None;
            }

            if WinHttpSendRequest(req.raw(), null(), 0, null(), 0, 0, 0) == 0
                || WinHttpReceiveResponse(req.raw(), null_mut()) == 0
            {
                return None;
            }

            let ws = WinHttpHandle::new(WinHttpWebSocketCompleteUpgrade(req.raw(), 0))?;
            drop(req);

            Some(Self {
                _session: session,
                _conn: conn,
                ws,
                port,
            })
        }
    }

    /// Tries preferred port first (`3001` TLS on modern webOS 22+, fallback to `3000` plain on legacy webOS 4–6).
    fn connect_auto(ip: &str, preferred_port: u16, connect_ms: i32, recv_ms: i32) -> Option<Self> {
        let ports = if preferred_port == WEBOS_PORT_PLAIN {
            [WEBOS_PORT_PLAIN, WEBOS_PORT_TLS]
        } else {
            [WEBOS_PORT_TLS, WEBOS_PORT_PLAIN]
        };
        for p in ports {
            if let Some(s) = Self::connect_on_port(ip, p, connect_ms, recv_ms) {
                return Some(s);
            }
        }
        None
    }

    fn send_text(&self, payload: &str) -> Result<(), u32> {
        unsafe {
            let rc = WinHttpWebSocketSend(
                self.ws.raw(),
                WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE,
                payload.as_ptr() as *const c_void,
                payload.len() as u32,
            );
            if rc == 0 {
                Ok(())
            } else {
                Err(rc)
            }
        }
    }

    fn recv_text(&self) -> Result<String, u32> {
        unsafe {
            let mut full = Vec::with_capacity(1024);
            let mut chunk = [0u8; 4096];
            loop {
                let mut read = 0u32;
                let mut buf_type = 0i32;
                let rc = WinHttpWebSocketReceive(
                    self.ws.raw(),
                    chunk.as_mut_ptr() as *mut c_void,
                    chunk.len() as u32,
                    &mut read,
                    &mut buf_type,
                );
                if rc != 0 {
                    return Err(rc);
                }
                full.extend_from_slice(&chunk[..read as usize]);
                // 2 = UTF8_MESSAGE (complete), 3 = UTF8_FRAGMENT (more coming)
                if buf_type != 3 || full.len() > 65536 {
                    break;
                }
            }
            Ok(String::from_utf8_lossy(&full).into_owned())
        }
    }

    fn close_graceful(&self) {
        unsafe {
            let _ = WinHttpWebSocketClose(
                self.ws.raw(),
                WINHTTP_WEB_SOCKET_SUCCESS_CLOSE_STATUS as u16,
                null(),
                0,
            );
        }
    }
}

/// Builds the modern LG webOS SSAP `register` payload (strips legacy blacklisted `signed` block
/// and requests only least-privilege power/screen permissions).
pub fn build_register_payload(client_key: Option<&str>) -> String {
    let key_field = match client_key {
        Some(k) if !k.is_empty() => format!("\"client-key\":\"{}\",", k),
        _ => String::new(),
    };
    format!(
        "{{\"type\":\"register\",\"id\":\"register_0\",\"payload\":{{\"forcePairing\":false,\"pairingType\":\"PROMPT\",{}\"manifest\":{{\"manifestVersion\":1,\"appVersion\":\"1.1\",\"permissions\":[\"CONTROL_POWER\",\"READ_POWER_STATE\",\"CONTROL_TV_SCREEN\"]}}}}}}",
        key_field
    )
}

pub fn build_ssap_request(id: &str, uri: &str, payload_json: Option<&str>) -> String {
    match payload_json {
        Some(p) => format!(
            "{{\"id\":\"{}\",\"type\":\"request\",\"uri\":\"{}\",\"payload\":{}}}",
            id, uri, p
        ),
        None => format!(
            "{{\"id\":\"{}\",\"type\":\"request\",\"uri\":\"{}\"}}",
            id, uri
        ),
    }
}

/// Fast non-intrusive probe to check if an IP accepts LG webOS SSAP WebSocket upgrade on 3001 or 3000.
pub fn probe_device(ip: &str, timeout_ms: i32) -> Option<u16> {
    let ip = ip.trim();
    if ip.is_empty() {
        return None;
    }
    let sock = WebOsSocket::connect_auto(ip, WEBOS_PORT_TLS, timeout_ms, timeout_ms)?;
    let port = sock.port;
    sock.close_graceful();
    Some(port)
}

/// Interactive LG webOS pairing: sends SSAP `register` (`pairingType: "PROMPT"`), waits up to ~45s
/// (in 1.5s poll slices so cancellation is responsive) for the user to click **Allow** on the LG TV,
/// and returns the saved `client-key` + working port.
pub fn pair_device(ip: &str, cancel: &AtomicBool) -> Result<WebOsConfig, PairError> {
    let ip = ip.trim();
    if ip.is_empty() {
        return Err(PairError::ConnectionFailed);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(PairError::Cancelled);
    }
    let sock = WebOsSocket::connect_auto(ip, WEBOS_PORT_TLS, 2500, 1500)
        .ok_or(PairError::ConnectionFailed)?;

    let reg = build_register_payload(None);
    if sock.send_text(&reg).is_err() {
        return Err(PairError::ConnectionFailed);
    }

    // Up to 30 x 1.5s = 45s total wait while checking `cancel` promptly between slices
    for _ in 0..30 {
        if cancel.load(Ordering::Relaxed) {
            sock.close_graceful();
            return Err(PairError::Cancelled);
        }
        let msg = match sock.recv_text() {
            Ok(m) => m,
            Err(12002) => continue, // ERROR_WINHTTP_TIMEOUT — keep waiting unless cancelled
            Err(_) => return Err(PairError::ConnectionFailed),
        };
        let typ = extract_json_str(&msg, "type");
        if typ == "registered" {
            let key = extract_json_str(&msg, "client-key");
            sock.close_graceful();
            if key.is_empty() {
                return Err(PairError::ConnectionFailed);
            }
            return Ok(WebOsConfig {
                ip: ip.to_string(),
                client_key: key,
                port: sock.port,
                device_name: format!("LG webOS ({})", ip),
            });
        }
        if typ == "error" {
            sock.close_graceful();
            let err_str = extract_json_str(&msg, "error").to_ascii_lowercase();
            return Err(
                if err_str.contains("403")
                    || err_str.contains("reject")
                    || err_str.contains("cancel")
                {
                    PairError::Denied
                } else {
                    PairError::ConnectionFailed
                },
            );
        }
        // Otherwise typ == "response" (pairingType: PROMPT) -> keep waiting for user approval
    }
    sock.close_graceful();
    Err(PairError::Timeout)
}

fn authenticate_socket(cfg: &WebOsConfig, recv_ms: i32) -> Result<WebOsSocket, String> {
    if !cfg.is_configured() {
        return Err("webOS not paired".to_string());
    }
    let sock = WebOsSocket::connect_auto(&cfg.ip, cfg.port, 2000, recv_ms)
        .ok_or_else(|| "webOS connect failed".to_string())?;

    let reg = build_register_payload(Some(&cfg.client_key));
    sock.send_text(&reg)
        .map_err(|rc| format!("webOS register send failed ({})", rc))?;

    for _ in 0..4 {
        let msg = sock
            .recv_text()
            .map_err(|rc| format!("webOS handshake failed ({})", rc))?;
        let typ = extract_json_str(&msg, "type");
        if typ == "registered" {
            return Ok(sock);
        }
        if typ == "error" {
            return Err("webOS unauthorized — please re-pair".to_string());
        }
    }
    Err("webOS auth timeout".to_string())
}

fn is_ssap_error(resp: &str) -> bool {
    let trimmed = resp.trim();
    trimmed.is_empty()
        || extract_json_str(trimmed, "type") == "error"
        || trimmed.contains("\"returnValue\":false")
        || trimmed.contains("\"returnValue\": false")
}

fn send_screen_power(cfg: &WebOsConfig, turn_off: bool) -> Result<String, String> {
    let sock = authenticate_socket(cfg, 3500)?;
    let (modern_uri, legacy_uri, tag) = if turn_off {
        (
            "ssap://com.webos.service.tvpower/power/turnOffScreen",
            "ssap://com.webos.service.tv.power/turnOffScreen",
            "turnOffScreen",
        )
    } else {
        (
            "ssap://com.webos.service.tvpower/power/turnOnScreen",
            "ssap://com.webos.service.tv.power/turnOnScreen",
            "turnOnScreen",
        )
    };

    let req1 = build_ssap_request("req_1", modern_uri, Some("{\"standbyMode\":\"active\"}"));
    sock.send_text(&req1)
        .map_err(|rc| format!("webOS send failed ({})", rc))?;

    let modern_ok = match sock.recv_text() {
        Ok(resp1) if !is_ssap_error(&resp1) => true,
        _ => false,
    };

    if !modern_ok {
        // Automatic fallback for webOS 4.x legacy service namespace
        let req2 = build_ssap_request("req_2", legacy_uri, Some("{\"standbyMode\":\"active\"}"));
        sock.send_text(&req2)
            .map_err(|rc| format!("webOS legacy send failed ({})", rc))?;
        let resp2 = sock
            .recv_text()
            .map_err(|rc| format!("webOS legacy recv failed ({})", rc))?;
        if is_ssap_error(&resp2) {
            sock.close_graceful();
            return Err(format!("webOS {} rejected by TV", tag));
        }
    }

    std::thread::sleep(Duration::from_millis(200));
    sock.close_graceful();
    Ok(format!("OK (webOS {})", tag))
}

/// Physically turns off the LG webOS OLED panel while keeping HDMI/eARC audio active.
pub fn turn_off_screen(cfg: &WebOsConfig) -> Result<String, String> {
    send_screen_power(cfg, true)
}

/// Wakes the LG webOS OLED panel back on.
pub fn turn_on_screen(cfg: &WebOsConfig) -> Result<String, String> {
    send_screen_power(cfg, false)
}

/// Queries LG webOS `getPowerState` (with automatic webOS 4.x legacy namespace fallback)
/// and normalizes to `"on"`, `"screenoff"`, or `"standby"`.
pub fn get_power_state(cfg: &WebOsConfig) -> Option<String> {
    let sock = authenticate_socket(cfg, 2000).ok()?;
    let req1 = build_ssap_request(
        "ps_1",
        "ssap://com.webos.service.tvpower/power/getPowerState",
        None,
    );
    let mut raw_state = String::new();
    if sock.send_text(&req1).is_ok() {
        if let Ok(resp1) = sock.recv_text() {
            if !is_ssap_error(&resp1) {
                raw_state = extract_json_str(&resp1, "state").to_ascii_lowercase();
            }
        }
    }
    if raw_state.is_empty() {
        let req2 = build_ssap_request(
            "ps_2",
            "ssap://com.webos.service.tv.power/getPowerState",
            None,
        );
        if sock.send_text(&req2).is_ok() {
            if let Ok(resp2) = sock.recv_text() {
                if !is_ssap_error(&resp2) {
                    raw_state = extract_json_str(&resp2, "state").to_ascii_lowercase();
                }
            }
        }
    }
    sock.close_graceful();

    if raw_state.is_empty() {
        return None;
    }
    if raw_state.contains("screen off") || raw_state.contains("screen_off") {
        Some("screenoff".to_string())
    } else if raw_state.contains("active standby") || raw_state.contains("suspend") || raw_state.contains("standby") {
        Some("standby".to_string())
    } else if raw_state.contains("active") || raw_state == "on" {
        Some("on".to_string())
    } else {
        Some(raw_state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    // Minimal RFC 6455 SHA-1 + server frame helpers strictly for self-contained loopback unit test
    fn sha1(data: &[u8]) -> [u8; 20] {
        let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
        let bit_len = (data.len() as u64) * 8;
        let mut msg = data.to_vec();
        msg.push(0x80);
        while (msg.len() % 64) != 56 {
            msg.push(0);
        }
        msg.extend_from_slice(&bit_len.to_be_bytes());
        for chunk in msg.chunks_exact(64) {
            let mut w = [0u32; 80];
            for i in 0..16 {
                w[i] = u32::from_be_bytes([chunk[4*i], chunk[4*i+1], chunk[4*i+2], chunk[4*i+3]]);
            }
            for i in 16..80 {
                w[i] = (w[i-3] ^ w[i-8] ^ w[i-14] ^ w[i-16]).rotate_left(1);
            }
            let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
            for i in 0..80 {
                let (f, k) = match i {
                    0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                    20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                    40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                    _ => (b ^ c ^ d, 0xCA62C1D6),
                };
                let temp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(w[i]);
                e = d; d = c; c = b.rotate_left(30); b = a; a = temp;
            }
            h[0] = h[0].wrapping_add(a);
            h[1] = h[1].wrapping_add(b);
            h[2] = h[2].wrapping_add(c);
            h[3] = h[3].wrapping_add(d);
            h[4] = h[4].wrapping_add(e);
        }
        let mut out = [0u8; 20];
        for i in 0..5 {
            out[4*i..4*i+4].copy_from_slice(&h[i].to_be_bytes());
        }
        out
    }

    fn ws_read_client_text(stream: &mut impl Read) -> String {
        let mut hdr = [0u8; 2];
        stream.read_exact(&mut hdr).unwrap();
        let masked = (hdr[1] & 0x80) != 0;
        let mut len = (hdr[1] & 0x7F) as usize;
        if len == 126 {
            let mut ext = [0u8; 2];
            stream.read_exact(&mut ext).unwrap();
            len = u16::from_be_bytes(ext) as usize;
        }
        let mut mask = [0u8; 4];
        if masked {
            stream.read_exact(&mut mask).unwrap();
        }
        let mut data = vec![0u8; len];
        stream.read_exact(&mut data).unwrap();
        if masked {
            for i in 0..len {
                data[i] ^= mask[i % 4];
            }
        }
        String::from_utf8_lossy(&data).into_owned()
    }

    fn ws_write_server_text(stream: &mut impl Write, text: &str) {
        let b = text.as_bytes();
        let mut frame = vec![0x81u8];
        if b.len() < 126 {
            frame.push(b.len() as u8);
        } else {
            frame.push(126);
            frame.extend_from_slice(&(b.len() as u16).to_be_bytes());
        }
        frame.extend_from_slice(b);
        stream.write_all(&frame).unwrap();
    }

    #[test]
    fn test_ssap_payload_format() {
        let reg_new = build_register_payload(None);
        assert!(reg_new.contains("\"pairingType\":\"PROMPT\""));
        assert!(reg_new.contains("CONTROL_POWER"));
        assert!(reg_new.contains("READ_POWER_STATE"));
        assert!(reg_new.contains("CONTROL_TV_SCREEN"));
        assert!(!reg_new.contains("READ_RUNNING_APPS")); // least-privilege scopes only
        assert!(!reg_new.contains("WRITE_NOTIFICATION_TOAST"));
        assert!(!reg_new.contains("client-key"));
        assert!(!reg_new.contains("signed")); // must not include blacklisted legacy signed block

        let reg_auth = build_register_payload(Some("deadbeef1234"));
        assert!(reg_auth.contains("\"client-key\":\"deadbeef1234\""));

        let req = build_ssap_request("r1", "ssap://com.webos.service.tvpower/power/turnOffScreen", Some("{\"standbyMode\":\"active\"}"));
        assert!(req.contains("\"uri\":\"ssap://com.webos.service.tvpower/power/turnOffScreen\""));
        assert!(req.contains("\"standbyMode\":\"active\""));

        assert!(is_ssap_error(""));
        assert!(is_ssap_error(r#"{"type":"error","error":"404"}"#));
        assert!(is_ssap_error(r#"{"type":"response","payload":{"returnValue":false}}"#));
        assert!(!is_ssap_error(r#"{"type":"response","payload":{"returnValue":true}}"#));
    }

    #[test]
    fn test_webos_loopback_handshake_and_legacy_fallback() {
        // Real WinHTTP WebSocket client <-> local mock LG webOS SSAP server!
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut req_buf = [0u8; 2048];
            let n = s.read(&mut req_buf).unwrap();
            let req_str = String::from_utf8_lossy(&req_buf[..n]);
            let key = req_str
                .lines()
                .find(|l| l.to_ascii_lowercase().starts_with("sec-websocket-key:"))
                .unwrap()
                .split_once(':')
                .unwrap()
                .1
                .trim();
            let accept_in = format!("{}258EAFA5-E914-47DA-95CA-C5AB0DC85B11", key);
            let accept = crate::tizen::base64_encode(&sha1(accept_in.as_bytes()));
            let resp = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                accept
            );
            s.write_all(resp.as_bytes()).unwrap();

            // 1. Expect register message -> reply PROMPT then registered with client-key
            let m1 = ws_read_client_text(&mut s);
            assert!(m1.contains("\"type\":\"register\""));
            ws_write_server_text(&mut s, r#"{"type":"response","id":"register_0","payload":{"pairingType":"PROMPT","returnValue":true}}"#);
            ws_write_server_text(&mut s, r#"{"type":"registered","id":"register_0","payload":{"client-key":"lg_test_key_999"}}"#);

            // 2. Expect modern turnOffScreen -> simulate webOS 4.x 404 to test automatic fallback!
            let m2 = ws_read_client_text(&mut s);
            assert!(m2.contains("com.webos.service.tvpower/power/turnOffScreen"));
            ws_write_server_text(&mut s, r#"{"type":"error","id":"req_1","error":"404 no such service or method"}"#);

            // 3. Expect legacy webOS 4.x fallback turnOffScreen -> reply success!
            let m3 = ws_read_client_text(&mut s);
            assert!(m3.contains("com.webos.service.tv.power/turnOffScreen"));
            ws_write_server_text(&mut s, r#"{"type":"response","id":"req_2","payload":{"returnValue":true}}"#);
        });

        let sock = WebOsSocket::connect_on_port("127.0.0.1", port, 2000, 2000).unwrap();
        sock.send_text(&build_register_payload(None)).unwrap();
        let prompt = sock.recv_text().unwrap();
        assert!(prompt.contains("PROMPT"));
        let reg = sock.recv_text().unwrap();
        assert_eq!(extract_json_str(&reg, "client-key"), "lg_test_key_999");

        // Trigger modern turnOffScreen -> receive 404 -> verify legacy fallback
        sock.send_text(&build_ssap_request("req_1", "ssap://com.webos.service.tvpower/power/turnOffScreen", Some("{\"standbyMode\":\"active\"}"))).unwrap();
        let err_r = sock.recv_text().unwrap();
        assert!(err_r.contains("404"));
        sock.send_text(&build_ssap_request("req_2", "ssap://com.webos.service.tv.power/turnOffScreen", Some("{\"standbyMode\":\"active\"}"))).unwrap();
        let ok_r = sock.recv_text().unwrap();
        assert!(ok_r.contains("\"returnValue\":true"));
        sock.close_graceful();
        server.join().unwrap();
    }
}
