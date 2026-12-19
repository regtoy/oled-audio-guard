<div align="center">

<img src="docs/icon-active.png" alt="OLED Audio Guard" width="96" height="96" />

# OLED Audio Guard

**Multi-Monitor Audio-Only Mode & Smart OLED Burn-In Protection for Windows 10 / 11**

*Turn off your OLED display panel without cutting DisplayPort / HDMI audio — engineered in native Rust to ISO/IEC 25010 & Microsoft desktop performance standards.*

[![Release](https://img.shields.io/github/v/release/regtoy/oled-audio-guard?style=flat-square&color=0e72ed)](https://github.com/regtoy/oled-audio-guard/releases/latest)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20x64-0078D6?style=flat-square&logo=windows)](https://github.com/regtoy/oled-audio-guard/releases/latest)
[![Rust](https://img.shields.io/badge/Built%20with-Native%20Rust-orange?style=flat-square&logo=rust)](Cargo.toml)
[![License: MIT](https://img.shields.io/badge/License-MIT-22c55e?style=flat-square)](LICENSE)
[![ISO/IEC 25010](https://img.shields.io/badge/Standard-ISO%2FIEC%2025010-10b981?style=flat-square)](#-isoiec-25010--microsoft-performance-benchmarks)

[English](#-english) &nbsp;•&nbsp; [Türkçe](#-türkçe) &nbsp;•&nbsp; [Download v5.2.0](https://github.com/regtoy/oled-audio-guard/releases/latest) &nbsp;•&nbsp; [Benchmarks](#-isoiec-25010--microsoft-performance-benchmarks)

</div>

---

## Visual Overview

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/wizard-welcome.png" alt="Setup Wizard - Welcome & Language" width="100%" /><br />
      <sub><b>Step-by-Step Setup Wizard</b> — Bilingual EN/TR onboarding with live language switching</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/wizard-preferences.png" alt="Setup Wizard - Preferences" width="100%" /><br />
      <sub><b>Smart Protection Controls</b> — Per-monitor idle, wake on activity & multi-monitor options</sub>
    </td>
  </tr>
  <tr>
    <td align="center">
      <img src="docs/hotkey-dialog.png" alt="Custom Global Hotkey Dialog" width="380" /><br />
      <sub><b>Custom Global Hotkey</b> — Conflict-free key recorder in <code>Options → Hotkey...</code></sub>
    </td>
    <td align="center">
      <img src="docs/identify-badge.png" alt="Display Identifier Badge" width="300" /><br /><br />
      <img src="docs/icon-active.png" width="48" alt="Display On Tray Icon" /> &nbsp;&nbsp;&nbsp;
      <img src="docs/icon-audio-only.png" width="48" alt="Audio-Only Tray Icon" /><br />
      <sub><b>Display Identification & High-DPI Icons</b> — 4×4 MSAA SDF at exact taskbar DPI</sub>
    </td>
  </tr>
</table>

---

<a id="-english"></a>
## English

### Why OLED Audio Guard?

Modern OLED monitors and TVs often carry your primary speakers or headphone/soundbar passthrough over DisplayPort or HDMI. Putting Windows displays to sleep or sending DDC/CI DPMS Standby cuts the video link — **killing audio playback**. Leaving the OLED panel lit for hours while working on another monitor or listening to music accelerates burn-in.

**OLED Audio Guard** solves both problems natively with zero background bloat:

- **Audio-Only Panel Off (Customizable Global Hotkey — default `Ctrl + Alt + G`)**
  - **Conflict-Free Custom Hotkey (`Options → Hotkey...`):** Bind any preferred key combination (e.g., `Ctrl + Shift + O`, `Alt + F9`) or disable the shortcut entirely. Live OS conflict detection warns immediately if another app already claims a shortcut without losing your previous working binding.
  - **Samsung Tizen Displays (Hardware Panel Off):** Sends native local TLS WebSocket `KEY_PICTURE_OFF` over port `8002`, physically shutting down the OLED panel (`PowerState = pictureoff`) while keeping DisplayPort/HDMI audio active. Automatic wake synchronization detects if you wake the monitor with the physical remote.
  - **All Other OLED Displays (Universal 0 ms Blackout):** Displays a zero-VRAM true-black (`#000000`, 0-nit pixel-off) borderless curtain with hidden cursor — compatible with LG, ASUS, MSI, Dell/Alienware, Gigabyte, Sony, Philips, and any other OLED display.
- **Universal Multi-Monitor Engine (1, 2, 3+ Displays)**
  - Choose both your **Target Display** (panel to turn off) and **Safe Display** (destination for rescued windows) from the Setup Wizard or directly from the tray menu.
  - **Identify Displays:** Flashes sleek Windows 11 number badges (`1`, `2`, `3`...) on every connected monitor so even identical monitor models are unmistakable.
  - **Lock-Free Multi-Monitor Cursor Exclusion:** On 3–8 monitor setups (horizontal, vertical, L-shaped, negative coordinates), the cursor moves freely across **all remaining active displays** and stops smoothly at the sleeping display's border. Hold `Ctrl + Shift` to pass through temporarily.
  - **WorkArea-Aware Window Rescue:** Automatically moves open and maximized windows off the sleeping monitor onto the chosen Safe Display's work area (scaling proportionally across mixed resolutions such as 4K → 1080p) and restores their exact geometry when waking.
- **Smart Media-Aware OLED Burn-In Protection**
  - Sleeps the target OLED screen automatically after a configurable idle period (`Off / 5 / 10 / 15 / 20 / 30 min`) — even when Windows display sleep is set to *Never*.
  - **Never interrupts videos or games:** Combines native Windows `CallNtPowerInformation(SystemExecutionState)` (`ES_DISPLAY_REQUIRED`), fullscreen window detection, and a single pre-allocated `64×36` DIBSection motion check (zero heap allocations per tick).
  - Supports **Independent Target Idle** (sleeps the OLED if static while you actively work on another monitor) and **Auto-Wake on Activity**.
- **Guided Setup Wizard & Zero-Dependency Installer**
  - Step-by-step onboarding: language selection, display picker with visual identification, fast local network Tizen discovery (sub-second Windows ARP + native Windows UPnP COM), one-click remote pairing & permission flow, and a live 2-second hardware panel test.
  - Bilingual **English** and **Türkçe** UI with instant live switching (no restart).

### Supported Displays

| Mode | Compatible Hardware | Audio Continuity |
| :--- | :--- | :--- |
| **Tizen Hardware Panel Off** | Samsung Odyssey OLED (`G80SD`, `G81SF`, `G85SB`, `G95SC`, `G60SD`), Smart Monitor (`M7`/`M8`), Samsung OLED / QLED TVs (`S90C`/`S95C`/`S90D`/`S95D`, etc.) on LAN | Full DisplayPort / HDMI / eARC audio active |
| **Instant Blackout (0 ms)** | **All OLED displays** (LG, ASUS ROG, MSI, Dell Alienware, Gigabyte AORUS, Sony, Philips, Samsung non-Tizen, etc.) | Full DisplayPort / HDMI audio active (0-nit pixels off) |

### Installation

1. Download **`OLEDAudioGuard-v5.2.0-Setup-x64.exe`** from the [**Latest Release**](https://github.com/regtoy/oled-audio-guard/releases/latest).
2. Run the installer — **no administrator (UAC) privileges required** (installs per-user to `%LOCALAPPDATA%\Programs\OLED Audio Guard` with Start Menu shortcut & Windows Apps uninstaller).
3. Follow the **Setup Wizard** to select your target display, safe display, and (optionally) scan & pair your Samsung Tizen display on the local network.
4. Prefer portable usage? Download **`OLEDAudioGuard-v5.2.0-Portable-x64.zip`**, extract, and run `OLEDAudioGuard.exe`.

> **Tip (Windows 11 Taskbar):** Drag the OLED Audio Guard icon out of the `^` overflow tray onto your taskbar to keep live status visible at a glance.

---

<a id="-türkçe"></a>
## Türkçe

### Neden OLED Audio Guard?

Modern OLED monitör ve TV'lerde hoparlör ya da ses sistemi bağlantısı DisplayPort / HDMI üzerinden taşınır. Windows ekran kapatma veya DDC/CI uyku komutları görüntü sinyalini kestiği için **ses de kesilir**. Ekranı sürekli açık bırakmak ise statik görüntülerde OLED yanığı (burn-in) riskini artırır.

**OLED Audio Guard**, tek bir hafif native Rust uygulaması ile bu sorunu çözer:

- **Sadece Ses Modu (Özelleştirilebilir Kısayol — varsayılan `Ctrl + Alt + G`)**
  - **Çakışma Korumalı Kısayol Belirleme (`Seçenekler → Kısayol Tuşu...`):** Sisteminizde başka bir uygulama ile çakışma olmaması için istediğiniz tuş kombinasyonunu (ör. `Ctrl + Shift + O`, `Alt + F9`) atayabilir veya kısayolu tamamen kapatabilirsiniz. Canlı çakışma denetimi dolu olan kombinasyonları anında bildirir.
  - **Samsung Tizen Donanım Panel Kapatma:** Yerel ağ üzerinden güvenli WinHTTP TLS WebSocket (`wss://<IP>:8002`) ile `KEY_PICTURE_OFF` komutunu gönderir; panel fiziksel olarak kapanırken (`PowerState = pictureoff`) DisplayPort/HDMI ses çıkışı kesintisiz çalışmaya devam eder. Monitörü fiziksel kumandayla açtığınızda durum otomatik senkronize edilir.
  - **Tüm OLED Ekranlar İçin Anlık Siyah Ekran (0 ms):** Tizen olmayan tüm OLED monitörlerde (LG, ASUS, MSI, Dell/Alienware, Gigabyte vb.) imleci gizleyen 0-nit gerçek siyah perdeyle pikselleri tamamen kapatır.
- **Evrensel Çoklu Ekran Mimarisi (1, 2, 3+ Monitör)**
  - Hem **Hedef Ekranı** (paneli kapatılacak) hem **Güvenli Ekranı** (pencerelerin taşınacağı) Sihirbazdan veya tepsi menüsündeki **Ekranlar** bölümünden seçebilirsiniz.
  - **Ekranları Tanımla:** Bağlı tüm monitörlerde 2.5 saniyeliğine şık Windows 11 numara rozeti (`1`, `2`, `3`...) göstererek hangi fiziksel ekranı seçtiğinizi netleştirir.
  - **Çoklu Monitör İmleç Koruması:** 3 veya daha fazla ekranlı düzenlerde imleç yalnızca kapalı hedef ekrana giremez; diğer tüm aktif ekranlar arasında özgürce dolaşır (`Ctrl + Shift` ile geçici geçiş).
  - **Pencere Kurtarma & Geri Yükleme:** Açık ve tam ekran (maximized) pencereleri seçili güvenli ekranın çalışma alanına (farklı çözünürlüklerde orantılı ölçekleyerek) taşır; ekran açıldığında eski konumlarına geri getirir.
- **Akıllı İçerik Korumalı Otomatik OLED Uyku**
  - Windows güç ayarında ekran kapatma *Hiçbir Zaman* seçili olsa dahi, belirlenen süre (`Kapalı / 5 / 10 / 15 / 20 / 30 dk`) boyunca hareketsiz kalan hedef OLED ekranı otomatik kapatır.
  - **Video / oyun oynatırken kapatmaz:** Windows native `SystemExecutionState` (`DisplayRequired`), tam ekran pencere tespiti ve sıfır bellek ayırmalı `64×36` DIBSection hareket algılamayı birlikte kullanır.
- **Adım Adım Kurulum Sihirbazı ve Çift Dil**
  - Kurulum sonrası otomatik açılan 4 adımlı sihirbazla ekran seçimi, yerel ağda otomatik Tizen tarama (ARP + Windows Native UPnP), kumandadan tek tıkla izin alma/eşleştirme ve 2 saniyelik canlı panel testi sunar.
  - **Türkçe** ve **English** arasında yeniden başlatma gerektirmeden anlık geçiş yapar.

### Kurulum

1. [**Son Sürüm (Releases)**](https://github.com/regtoy/oled-audio-guard/releases/latest) sayfasından **`OLEDAudioGuard-v5.2.0-Setup-x64.exe`** dosyasını indirin.
2. Çalıştırın (**yönetici izni gerektirmez**; Başlat Menüsü kısayolu ve Program Ekle/Kaldır desteğiyle kurulur).
3. Açılan **Kurulum Sihirbazı** ile ekranlarınızı seçip isteğe bağlı Tizen eşleştirmesini tamamlayın.
4. Kurulumsuz kullanım için **`OLEDAudioGuard-v5.2.0-Portable-x64.zip`** paketini kullanabilirsiniz.

---

## ISO/IEC 25010 & Microsoft Performance Benchmarks

Measured live on Windows 11 Pro 26H2 (Dual 4K @ 150% DPI) after running Setup Wizard, Display Identification, and Tizen hardware sleep/wake cycles:

| Metric | Microsoft / ISO 25010 Target | Measured (v5.2.0) | Status |
| :--- | :--- | :--- | :---: |
| **Cold Start** | `< 1500 ms` | **8 – 12 ms** | Pass |
| **Input Latency (IPC + Rescue + Hook)** | `< 50 ms` | **17.9 ms** | Pass |
| **UI Thread Blocking** | `0 ms` (60+ FPS responsive) | **0 ms** (all network/I/O off UI thread) | Pass |
| **Idle System CPU (10s window)** | `0% – 1%` | **0.0098%** (`0.031s / 10s`) | Pass |
| **Memory Leak (10s idle)** | `0 bytes` | **+0 bytes** (`4.5 – 6.9 MB` flat) | Pass |
| **GDI / USER / OS Handle Leak** | `0` | **+0 GDI / +0 USER / +0 Handles** | Pass |
| **Binary Footprint** | Minimal, zero external runtime | **~510 KB** app / **~870 KB** installer | Pass |

---

## Architecture

Zero heavy frameworks (no Electron, no .NET runtime, no WebView2) — built purely on **Rust** + **Windows API (`windows-sys`)**:

```mermaid
flowchart LR
    UI["Win32 UI Thread<br/>(Tray, Wizard, Identify, Hotkey)<br/>0 ms Blocking"]
    TW["tizen-worker Thread<br/>WinHTTP Schannel TLS<br/>wss://:8002 & http://:8001"]
    MW["oled-monitor Thread<br/>OS Idle + DisplayRequired<br/>Zero-Alloc 64x36 DIB Motion"]
    IPC["ipc-listener Thread<br/>Named Kernel Events<br/>(--toggle / --wizard / --quit)"]
    HOOK["WH_MOUSE_LL<br/>Lock-Free Atomic Multi-Monitor<br/>Cursor Exclusion"]

    IPC -- "PostMessageW" --> UI
    MW -- "PostMessageW" --> UI
    UI -- "mpsc channel" --> TW
    TW -- "PostMessageW" --> UI
    UI -. "atomic topology" .-> HOOK
```

### CLI Automation & Shortcuts

| Shortcut / Flag | Action |
| :--- | :--- |
| `Ctrl + Alt + G` *(customizable in `Options → Hotkey...`)* | Toggle Audio-Only / Panel Off mode |
| `Ctrl + Shift` *(hold while locked)* | Temporarily allow cursor onto sleeping monitor |
| `OLEDAudioGuard.exe --toggle` | Toggle Audio-Only mode via IPC |
| `OLEDAudioGuard.exe --audio-only` | Enter Audio-Only / Panel Off mode |
| `OLEDAudioGuard.exe --display-on` | Wake display and restore rescued windows |
| `OLEDAudioGuard.exe --wizard` | Open Setup Wizard |
| `OLEDAudioGuard.exe --hotkey` | Open Global Hotkey configuration dialog |
| `OLEDAudioGuard.exe --identify` | Flash visual identification badges on all displays |
| `OLEDAudioGuard.exe --quit` | Wake display cleanly and exit |
| `OLEDAudioGuard-Setup.exe --silent` | Unattended per-user installation |
| `Uninstall.exe --uninstall` | Cleanly uninstall app, shortcuts, and registry entries |

---

## Build from Source

**Prerequisites:** Windows 10/11 x64, [Rust stable MSVC toolchain](https://rustup.rs/), and Visual Studio Build Tools with Windows 10/11 SDK (`rc.exe`).

```powershell
# 1. Run unit tests
cargo test

# 2. Build the main application (target\release\OLEDAudioGuard.exe)
cargo build --release

# 3. Build the self-contained Setup Installer (installer\target\release\OLEDAudioGuard-Setup.exe)
cargo build --release --manifest-path installer/Cargo.toml
```

---

## Security & Privacy

- **100% Local & Offline:** Communicates strictly over your local LAN with your paired Samsung Tizen display (`:8001` / `:8002`). Zero telemetry, zero analytics, zero cloud connections.
- **Explicit Remote Approval:** Tizen pairing always requires physical user approval (**Allow**) on the display remote; the resulting token is stored locally under `%APPDATA%\OLEDAudioGuard\tizen.json`.
- **Fail-Safe Input Guarantee:** A Rust panic hook and `WM_ENDSESSION` handler guarantee that the low-level mouse hook is always uninstalled immediately on exit or error.

---

## License

Licensed under the [MIT License](LICENSE).
