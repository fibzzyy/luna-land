use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MonitorRect {
    pub index: usize,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub is_primary: bool,
}

impl MonitorRect {
    pub fn width(&self) -> i32 {
        (self.right - self.left).max(320)
    }

    #[allow(dead_code)]
    pub fn height(&self) -> i32 {
        (self.bottom - self.top).max(240)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrivacyUsage {
    pub mic_in_use: bool,
    pub mic_app: Option<String>,
    pub cam_in_use: bool,
    pub cam_app: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct MemoryMetrics {
    pub private_bytes: u64,
    pub working_set_bytes: u64,
    pub private_mb: f64,
    pub working_set_mb: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemStats {
    pub cpu_pct: u8,
    pub ram_pct: u8,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CpuSampler {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    initialized: bool,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct SystemGlyph {
    pub xmin: i32,
    pub ymin: i32,
    pub width: usize,
    pub height: usize,
    pub advance_width: f32,
    pub bitmap: Vec<u8>,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub day_of_year: u32,
}

#[allow(dead_code)]
impl LocalTime {
    pub fn date_iso(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
    pub fn hhmm(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }
}

pub fn extract_otp(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let len = i - start;
            let left_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
            let right_ok = i == bytes.len() || !bytes[i].is_ascii_alphanumeric();
            if (4..=8).contains(&len) && left_ok && right_ok {
                return Some(text[start..i].to_string());
            }
        } else {
            i += 1;
        }
    }
    None
}

#[cfg(windows)]
mod imp {
    use super::{CpuSampler, LocalTime, MemoryMetrics, MonitorRect, PrivacyUsage, SystemGlyph, SystemStats};
    use std::ffi::c_void;
    use std::net::{Ipv4Addr, ToSocketAddrs};
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use windows_sys::Win32::Foundation::{
        FILETIME, GlobalFree, HWND, INVALID_HANDLE_VALUE, LPARAM, POINT, RECT, SYSTEMTIME,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CLIP_DEFAULT_PRECIS,
        CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, EnumDisplayMonitors, FIXED, GDI_ERROR, GGI_MARK_NONEXISTING_GLYPHS,
        GGO_GRAY8_BITMAP, GLYPHMETRICS, GetDC, GetGlyphIndicesW, GetGlyphOutlineW, GetMonitorInfoW,
        HDC, HMONITOR, MAT2, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
        MonitorFromWindow, OUT_TT_PRECIS, ReleaseDC, SRCCOPY, SelectObject,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_BINARY, REG_QWORD, REG_SZ,
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegEnumKeyExW, RegOpenKeyExW,
        RegQueryValueExW, RegSetValueExW,
    };
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        ICMP_ECHO_REPLY, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho,
    };
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GetProcessHeap, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
        HeapCompact, SetProcessWorkingSetSizeEx,
    };
    use windows_sys::Win32::System::Power::{
        GetSystemPowerStatus, SYSTEM_POWER_STATUS, SetSuspendState,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        K32EmptyWorkingSet, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Shutdown::LockWorkStation;
    use windows_sys::Win32::System::SystemInformation::{
        GetLocalTime, GetSystemTime, GlobalMemoryStatusEx, MEMORYSTATUSEX,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentProcessId, GetSystemTimes,
    };
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, GetSaveFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST,
        OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{KEYEVENTF_KEYUP, keybd_event};
    use windows_sys::Win32::UI::Shell::{
        QUNS_ACCEPTS_NOTIFICATIONS, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
        SHQueryUserNotificationState, ShellExecuteW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetForegroundWindow, GetSystemMetrics,
        GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowThreadProcessId,
        IsWindowVisible, IsZoomed, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, ShowWindow, WS_CAPTION,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_THICKFRAME,
    };

    const CF_DIB: u32 = 8;
    const CF_UNICODETEXT: u32 = 13;
    const CF_HDROP: u32 = 15;

    #[repr(C)]
    struct DropFilesHeader {
        p_files: u32,
        pt_x: i32,
        pt_y: i32,
        f_nc: i32,
        f_wide: i32,
    }

    pub fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    pub fn memory_metrics() -> MemoryMetrics {
        unsafe {
            let mut pmc: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
            pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            let ok = K32GetProcessMemoryInfo(
                GetCurrentProcess(),
                &mut pmc as *mut PROCESS_MEMORY_COUNTERS_EX as *mut _,
                pmc.cb,
            );
            if ok != 0 {
                let priv_b = pmc.PrivateUsage as u64;
                let ws_b = pmc.WorkingSetSize as u64;
                MemoryMetrics {
                    private_bytes: priv_b,
                    working_set_bytes: ws_b,
                    private_mb: (priv_b as f64) / (1024.0 * 1024.0),
                    working_set_mb: (ws_b as f64) / (1024.0 * 1024.0),
                }
            } else {
                MemoryMetrics::default()
            }
        }
    }

    pub fn trim_working_set() {
        unsafe {
            let heap = GetProcessHeap();
            if !heap.is_null() {
                let _ = HeapCompact(heap, 0);
            }
            let proc = GetCurrentProcess();
            let _ = K32EmptyWorkingSet(proc);
            let _ = SetProcessWorkingSetSizeEx(proc, usize::MAX, usize::MAX, 0);
        }
    }

    pub fn battery_status() -> (Option<u8>, bool) {
        unsafe {
            let mut status: SYSTEM_POWER_STATUS = std::mem::zeroed();
            if GetSystemPowerStatus(&mut status) != 0 {
                let pct = (status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent);
                return (pct, status.ACLineStatus == 1);
            }
        }
        (None, false)
    }

    fn ft_to_u64(ft: FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
    }

    pub fn sample_system_stats(sampler: &mut CpuSampler) -> SystemStats {
        let mut stats = SystemStats::default();
        unsafe {
            let mut idle: FILETIME = std::mem::zeroed();
            let mut kernel: FILETIME = std::mem::zeroed();
            let mut user: FILETIME = std::mem::zeroed();
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
                let i = ft_to_u64(idle);
                let k = ft_to_u64(kernel);
                let u = ft_to_u64(user);
                if sampler.initialized {
                    let di = i.saturating_sub(sampler.prev_idle);
                    let dk = k.saturating_sub(sampler.prev_kernel);
                    let du = u.saturating_sub(sampler.prev_user);
                    let total = dk.saturating_add(du);
                    if total > 0 {
                        let busy = total.saturating_sub(di);
                        stats.cpu_pct = ((busy.saturating_mul(100)) / total).min(100) as u8;
                    }
                }
                sampler.prev_idle = i;
                sampler.prev_kernel = k;
                sampler.prev_user = u;
                sampler.initialized = true;
            }

            let mut mem: MEMORYSTATUSEX = std::mem::zeroed();
            mem.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut mem) != 0 {
                stats.ram_pct = mem.dwMemoryLoad.min(100) as u8;
                let gb = 1024.0 * 1024.0 * 1024.0;
                stats.ram_total_gb = (mem.ullTotalPhys as f64 / gb) as f32;
                stats.ram_used_gb = ((mem.ullTotalPhys.saturating_sub(mem.ullAvailPhys)) as f64 / gb) as f32;
            }
        }
        stats
    }

    pub fn ping_host(host: &str) -> Result<u32, String> {
        let ipv4: Ipv4Addr = if let Ok(ip) = host.parse() {
            ip
        } else {
            (host, 80)
                .to_socket_addrs()
                .map_err(|_| format!("DNS failed for {host}"))?
                .find_map(|addr| match addr {
                    std::net::SocketAddr::V4(v4) => Some(*v4.ip()),
                    _ => None,
                })
                .ok_or_else(|| format!("No IPv4 for {host}"))?
        };
        let dest = u32::from_ne_bytes(ipv4.octets());
        let payload = b"lunare-ping-echo";
        let mut reply_buf = vec![0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + payload.len() + 32];
        unsafe {
            let handle = IcmpCreateFile();
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                return Err("ICMP unavailable".into());
            }
            let count = IcmpSendEcho(
                handle,
                dest,
                payload.as_ptr() as *const c_void,
                payload.len() as u16,
                std::ptr::null(),
                reply_buf.as_mut_ptr() as *mut c_void,
                reply_buf.len() as u32,
                1400,
            );
            IcmpCloseHandle(handle);
            if count == 0 {
                return Err("Timeout".into());
            }
            let reply = std::ptr::read_unaligned(reply_buf.as_ptr() as *const ICMP_ECHO_REPLY);
            if reply.Status != 0 {
                return Err(format!("ICMP err {}", reply.Status));
            }
            Ok(reply.RoundTripTime)
        }
    }

    pub fn suppress_osd_hwnd(hwnd: HWND) -> bool {
        if hwnd.is_null() {
            return false;
        }
        unsafe {
            if GetWindowTextLengthW(hwnd) != 0 {
                return false;
            }
            let mut cls = [0u16; 64];
            let len = GetClassNameW(hwnd, cls.as_mut_ptr(), cls.len() as i32);
            if len <= 0 {
                return false;
            }
            let name = String::from_utf16_lossy(&cls[..len as usize]);
            let is_win11_osd = name == "XamlExplorerHostIslandWindow";
            let is_win10_osd = name == "NativeHWNDHost";
            if !is_win11_osd && !is_win10_osd {
                return false;
            }
            let mut wr: RECT = std::mem::zeroed();
            if GetWindowRect(hwnd, &mut wr) == 0 {
                return false;
            }
            let w = wr.right - wr.left;
            let h = wr.bottom - wr.top;
            // Tighten Win11 OSD height so ~145px taskbar live-preview thumbnails are never hidden
            let max_h = if is_win11_osd { 116 } else { 180 };
            if !(110..=520).contains(&w) || !(32..=max_h).contains(&h) {
                return false;
            }
            if is_win11_osd {
                let sw = GetSystemMetrics(SM_CXSCREEN);
                let sh = GetSystemMetrics(SM_CYSCREEN);
                let cx = (wr.left + wr.right) / 2;
                if sw > 0 && sh > 0 && ((cx - sw / 2).abs() > sw / 5 || wr.top < (sh * 55) / 100) {
                    return false;
                }
            }
            if IsWindowVisible(hwnd) != 0 {
                ShowWindow(hwnd, SW_HIDE);
            }
            true
        }
    }

    pub fn suppress_legacy_osd_window() -> bool {
        let mut hid_any = false;
        for cls_name in ["XamlExplorerHostIslandWindow", "NativeHWNDHost"] {
            let cls = wide(cls_name);
            let mut cur: HWND = std::ptr::null_mut();
            loop {
                cur = unsafe { FindWindowExW(std::ptr::null_mut(), cur, cls.as_ptr(), std::ptr::null()) };
                if cur.is_null() {
                    break;
                }
                if suppress_osd_hwnd(cur) {
                    hid_any = true;
                }
            }
        }
        hid_any
    }

    pub fn lock_workstation() {
        unsafe {
            let _ = LockWorkStation();
        }
    }

    pub fn sleep_system() {
        unsafe {
            let _ = SetSuspendState(false, false, false);
        }
    }

    pub fn restart_system() {
        let _ = std::process::Command::new("shutdown.exe")
            .args(["/r", "/t", "0"])
            .creation_flags(0x0800_0000)
            .spawn();
    }

    pub fn shutdown_system() {
        let _ = std::process::Command::new("shutdown.exe")
            .args(["/s", "/t", "0"])
            .creation_flags(0x0800_0000)
            .spawn();
    }

    pub fn is_windows_shell_overlay_class(name: &str) -> bool {
        matches!(
            name,
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "XamlExplorerHostIslandWindow"
                | "MultitaskingViewFrame"
                | "TaskSwitcherWnd"
                | "TaskSwitcherOverlayWnd"
                | "ForegroundStaging"
                | "Windows.UI.Core.CoreWindow"
                | "Windows.UI.Input.InputSite.WindowClass"
                | "Shell_InputSwitchTopLevelWindow"
                | "TopLevelWindowForOverflowXamlIsland"
                | "Xaml_WindowedPopupClass"
                | "NotifyIconOverflowWindow"
                | "Shell_Dim"
                | "LivePreview"
                | "EdgeUiInputTopWndClass"
                | "LockScreenBackstopFrame"
                | "DummyDWMListenerWindow"
                | "ControlCenterWindow"
                | "PopupHost"
                | "ThumbnailDeviceHelperWnd"
        )
    }

    pub fn enumerate_monitors() -> Vec<MonitorRect> {
        unsafe extern "system" fn enum_proc(
            hmon: HMONITOR,
            _hdc: HDC,
            _rc: *mut RECT,
            data: LPARAM,
        ) -> i32 {
            let list = unsafe { &mut *(data as *mut Vec<MonitorRect>) };
            let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if unsafe { GetMonitorInfoW(hmon, &mut mi) } != 0 {
                let r = mi.rcMonitor;
                let is_primary = (mi.dwFlags & 1) != 0;
                list.push(MonitorRect {
                    index: list.len() + 1,
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                    is_primary,
                });
            }
            1
        }

        let mut list: Vec<MonitorRect> = Vec::new();
        unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(enum_proc),
                &mut list as *mut Vec<MonitorRect> as LPARAM,
            );
        }
        // Order primary first, then left-to-right so Monitor 1..N is predictable
        list.sort_by(|a, b| {
            b.is_primary
                .cmp(&a.is_primary)
                .then_with(|| a.left.cmp(&b.left))
                .then_with(|| a.top.cmp(&b.top))
        });
        for (i, m) in list.iter_mut().enumerate() {
            m.index = i + 1;
        }
        if list.is_empty() {
            let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1024);
            let sh = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(768);
            list.push(MonitorRect {
                index: 1,
                left: 0,
                top: 0,
                right: sw,
                bottom: sh,
                is_primary: true,
            });
        }
        list
    }

    pub fn resolve_target_monitor(mode: &str, cursor_pt: Option<(i32, i32)>) -> MonitorRect {
        let monitors = enumerate_monitors();
        let mode_lc = mode.trim().to_ascii_lowercase();
        if mode_lc == "cursor" {
            if let Some((cx, cy)) = cursor_pt {
                unsafe {
                    let hmon = MonitorFromPoint(POINT { x: cx, y: cy }, MONITOR_DEFAULTTONEAREST);
                    let mut mi: MONITORINFO = std::mem::zeroed();
                    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                    if GetMonitorInfoW(hmon, &mut mi) != 0 {
                        let r = mi.rcMonitor;
                        if let Some(found) = monitors.iter().find(|m| {
                            m.left == r.left
                                && m.top == r.top
                                && m.right == r.right
                                && m.bottom == r.bottom
                        }) {
                            return *found;
                        }
                        return MonitorRect {
                            index: 1,
                            left: r.left,
                            top: r.top,
                            right: r.right,
                            bottom: r.bottom,
                            is_primary: (mi.dwFlags & 1) != 0,
                        };
                    }
                }
            }
        } else if let Ok(idx) = mode_lc.parse::<usize>() {
            if idx >= 1 && idx <= monitors.len() {
                return monitors[idx - 1];
            }
        }
        monitors
            .iter()
            .copied()
            .find(|m| m.is_primary)
            .unwrap_or(monitors[0])
    }

    pub fn monitor_dpi_scale(mon: &MonitorRect, fallback_hwnd: HWND) -> f32 {
        unsafe {
            let pt = POINT {
                x: mon.left + mon.width() / 2,
                y: mon.top + 16,
            };
            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            if !hmon.is_null() {
                let mut dx = 96u32;
                let mut dy = 96u32;
                if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) == 0 && dx >= 72 {
                    return (dx as f32 / 96.0).clamp(0.75, 4.0);
                }
            }
            if !fallback_hwnd.is_null() {
                let dpi = GetDpiForWindow(fallback_hwnd);
                if dpi >= 72 {
                    return (dpi as f32 / 96.0).clamp(0.75, 4.0);
                }
            }
        }
        1.0
    }

    fn clean_consent_app_name(raw_key: &str) -> String {
        let mut s = raw_key.replace('#', "\\");
        if let Some(pos) = s.rfind('\\') {
            s = s[pos + 1..].to_string();
        }
        if let Some(pos) = s.find('_') {
            // Packaged UWP name like Microsoft.WindowsCamera_8wekyb3d8bbwe
            let prefix = &s[..pos];
            if let Some(dot) = prefix.rfind('.') {
                s = prefix[dot + 1..].to_string();
            } else {
                s = prefix.to_string();
            }
        }
        let s = s
            .trim_end_matches(".exe")
            .trim_end_matches(".EXE")
            .trim()
            .to_string();
        if s.is_empty() {
            "App".to_string()
        } else {
            let mut chars = s.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => "App".to_string(),
            }
        }
    }

    fn scan_consent_key(subpath: &str) -> Option<String> {
        let path_w = wide(subpath);
        let start_w = wide("LastUsedTimeStart");
        let stop_w = wide("LastUsedTimeStop");
        unsafe {
            let mut hroot: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, path_w.as_ptr(), 0, KEY_READ, &mut hroot) != 0 {
                return None;
            }
            let mut active_app: Option<String> = None;
            let mut idx = 0u32;
            let mut name_buf = [0u16; 260];
            loop {
                let mut name_len = name_buf.len() as u32;
                if RegEnumKeyExW(
                    hroot,
                    idx,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                ) != 0
                {
                    break;
                }
                idx += 1;
                if idx > 1024 {
                    break;
                }
                let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                if sub_name.eq_ignore_ascii_case("NonPackaged") {
                    continue;
                }
                let mut hsub: HKEY = std::ptr::null_mut();
                if RegOpenKeyExW(hroot, name_buf.as_ptr(), 0, KEY_READ, &mut hsub) != 0 {
                    continue;
                }
                let mut start_val: u64 = 0;
                let mut stop_val: u64 = 1;
                let mut ty = 0u32;
                let mut sz = 8u32;
                let got_start = RegQueryValueExW(
                    hsub,
                    start_w.as_ptr(),
                    std::ptr::null(),
                    &mut ty,
                    &mut start_val as *mut u64 as *mut u8,
                    &mut sz,
                ) == 0
                    && ty == REG_QWORD;
                let mut ty2 = 0u32;
                let mut sz2 = 8u32;
                let got_stop = RegQueryValueExW(
                    hsub,
                    stop_w.as_ptr(),
                    std::ptr::null(),
                    &mut ty2,
                    &mut stop_val as *mut u64 as *mut u8,
                    &mut sz2,
                ) == 0
                    && ty2 == REG_QWORD;
                RegCloseKey(hsub);
                if got_start && start_val > 0 && got_stop && stop_val == 0 {
                    let clean = clean_consent_app_name(&sub_name);
                    let low = clean.to_ascii_lowercase();
                    if !low.starts_with("luna land") && !low.starts_with("luna-land") {
                        active_app = Some(clean);
                        break;
                    }
                }
            }
            RegCloseKey(hroot);
            active_app
        }
    }

    pub fn query_privacy_usage() -> PrivacyUsage {
        let mic_app = scan_consent_key(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\NonPackaged",
        )
        .or_else(|| {
            scan_consent_key(
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone",
            )
        });
        let cam_app = scan_consent_key(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam\NonPackaged",
        )
        .or_else(|| {
            scan_consent_key(
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam",
            )
        });
        PrivacyUsage {
            mic_in_use: mic_app.is_some(),
            mic_app,
            cam_in_use: cam_app.is_some(),
            cam_app,
        }
    }

    pub fn is_fullscreen_app_active(self_hwnd: HWND, target_mon: Option<MonitorRect>) -> bool {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() || fg == self_hwnd || IsWindowVisible(fg) == 0 {
                return false;
            }
            let mut fg_pid = 0u32;
            GetWindowThreadProcessId(fg, &mut fg_pid);
            if fg_pid == GetCurrentProcessId() {
                return false;
            }
            let mut cls = [0u16; 128];
            let len = GetClassNameW(fg, cls.as_mut_ptr(), cls.len() as i32);
            if len > 0 {
                let name = String::from_utf16_lossy(&cls[..len as usize]);
                if is_windows_shell_overlay_class(&name) {
                    return false;
                }
            }
            let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(mon, &mut mi) == 0 {
                return false;
            }
            let mr = mi.rcMonitor;
            // On multi-monitor setups, only hide if the fullscreen window is on the SAME monitor as Luna Land
            if let Some(tm) = target_mon {
                if mr.left != tm.left || mr.top != tm.top || mr.right != tm.right || mr.bottom != tm.bottom {
                    return false;
                }
            }
            let mut state = 0i32;
            if SHQueryUserNotificationState(&mut state) == 0
                && (state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE)
            {
                return true;
            }
            if IsZoomed(fg) != 0 {
                return false;
            }
            let style = GetWindowLongW(fg, GWL_STYLE) as u32;
            if (style & WS_CAPTION) != 0 || (style & WS_THICKFRAME) != 0 {
                return false;
            }
            let ex_style = GetWindowLongW(fg, GWL_EXSTYLE) as u32;
            if (ex_style & (WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE)) != 0 {
                return false;
            }
            let mut wr: RECT = std::mem::zeroed();
            if GetWindowRect(fg, &mut wr) == 0 {
                return false;
            }
            wr.left <= mr.left && wr.top <= mr.top && wr.right >= mr.right && wr.bottom >= mr.bottom
        }
    }

    pub fn are_popups_suppressed() -> bool {
        unsafe {
            let mut state = 0i32;
            if SHQueryUserNotificationState(&mut state) == 0 && state != QUNS_ACCEPTS_NOTIFICATIONS {
                return true;
            }
        }
        false
    }

    pub fn is_top_edge_covered(self_hwnd: HWND, target_mon: Option<MonitorRect>) -> bool {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() || fg == self_hwnd || IsWindowVisible(fg) == 0 {
                return false;
            }
            let mut fg_pid = 0u32;
            GetWindowThreadProcessId(fg, &mut fg_pid);
            if fg_pid == GetCurrentProcessId() {
                return false;
            }
            let mut cls = [0u16; 128];
            let len = GetClassNameW(fg, cls.as_mut_ptr(), cls.len() as i32);
            if len > 0 {
                let name = String::from_utf16_lossy(&cls[..len as usize]);
                if is_windows_shell_overlay_class(&name) {
                    return false;
                }
            }
            let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(mon, &mut mi) == 0 {
                return false;
            }
            let mr = mi.rcMonitor;
            if let Some(tm) = target_mon {
                if mr.left != tm.left || mr.top != tm.top || mr.right != tm.right || mr.bottom != tm.bottom {
                    return false;
                }
            }
            if IsZoomed(fg) != 0 {
                return true;
            }
            let mut wr: RECT = std::mem::zeroed();
            if GetWindowRect(fg, &mut wr) == 0 {
                return false;
            }
            let cx = (mr.left + mr.right) / 2;
            wr.top <= mr.top + 14 && wr.left <= cx + 110 && wr.right >= cx - 110
        }
    }

    pub fn shell_open(target: &str) -> bool {
        let w = wide(target);
        unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                std::ptr::null(),
                w.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            ) as isize
                > 32
        }
    }

    pub fn send_vk(vk: u8) {
        unsafe {
            keybd_event(vk, 0, 0, 0);
            keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
        }
    }

    pub fn send_snip_hotkey(key: u8) {
        unsafe {
            keybd_event(0x5B, 0, 0, 0);
            keybd_event(0x10, 0, 0, 0);
            keybd_event(key, 0, 0, 0);
            keybd_event(key, 0, KEYEVENTF_KEYUP, 0);
            keybd_event(0x10, 0, KEYEVENTF_KEYUP, 0);
            keybd_event(0x5B, 0, KEYEVENTF_KEYUP, 0);
        }
    }

    pub fn send_ctrl_v() {
        unsafe {
            // Release Alt/Shift first in case user just released the Alt+Shift+Space hotkey
            keybd_event(0x12, 0, KEYEVENTF_KEYUP, 0);
            keybd_event(0x10, 0, KEYEVENTF_KEYUP, 0);
            keybd_event(0x11, 0, 0, 0);
            keybd_event(0x56, 0, 0, 0);
            keybd_event(0x56, 0, KEYEVENTF_KEYUP, 0);
            keybd_event(0x11, 0, KEYEVENTF_KEYUP, 0);
        }
    }

    #[allow(dead_code)]
    pub fn local_time() -> LocalTime {
        unsafe {
            let mut st: SYSTEMTIME = std::mem::zeroed();
            GetLocalTime(&mut st);
            from_system_time(st)
        }
    }

    #[allow(dead_code)]
    pub fn utc_time() -> LocalTime {
        unsafe {
            let mut st: SYSTEMTIME = std::mem::zeroed();
            GetSystemTime(&mut st);
            from_system_time(st)
        }
    }

    fn from_system_time(st: SYSTEMTIME) -> LocalTime {
        let year = st.wYear as i32;
        let month = st.wMonth as u32;
        let day = st.wDay as u32;
        let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
        let month_days = [0, 31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        let mut doy = day;
        for m in 1..month.min(13) {
            doy += month_days[m as usize];
        }
        LocalTime {
            year,
            month,
            day,
            hour: st.wHour as u32,
            minute: st.wMinute as u32,
            second: st.wSecond as u32,
            day_of_year: doy,
        }
    }

    pub fn clipboard_get_text() -> Option<String> {
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let handle = GetClipboardData(CF_UNICODETEXT);
            let result = if !handle.is_null() {
                let max_u16 = (GlobalSize(handle) / 2).min(65536);
                let ptr = GlobalLock(handle) as *const u16;
                if !ptr.is_null() && max_u16 > 0 {
                    let mut len = 0usize;
                    while len < max_u16 && *ptr.add(len) != 0 {
                        len += 1;
                    }
                    let slice = std::slice::from_raw_parts(ptr, len);
                    let text = String::from_utf16_lossy(slice);
                    GlobalUnlock(handle);
                    Some(text)
                } else {
                    if !ptr.is_null() {
                        GlobalUnlock(handle);
                    }
                    None
                }
            } else {
                None
            };
            CloseClipboard();
            result
        }
    }

    pub fn clipboard_set_text(text: &str) -> bool {
        let w = wide(text);
        let bytes = w.len() * 2;
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return false;
            }
            EmptyClipboard();
            let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if hmem.is_null() {
                CloseClipboard();
                return false;
            }
            let ptr = GlobalLock(hmem) as *mut u16;
            if ptr.is_null() {
                GlobalFree(hmem);
                CloseClipboard();
                return false;
            }
            std::ptr::copy_nonoverlapping(w.as_ptr(), ptr, w.len());
            GlobalUnlock(hmem);
            let ok = !SetClipboardData(CF_UNICODETEXT, hmem).is_null();
            if !ok {
                GlobalFree(hmem);
            }
            CloseClipboard();
            ok
        }
    }

    pub fn clipboard_set_files(paths: &[PathBuf]) -> bool {
        if paths.is_empty() {
            return false;
        }
        let mut units: Vec<u16> = Vec::new();
        for p in paths {
            let s = p.to_string_lossy();
            if s.is_empty() {
                continue;
            }
            units.extend(s.encode_utf16());
            units.push(0);
        }
        if units.is_empty() {
            return false;
        }
        units.push(0);
        let hdr_sz = std::mem::size_of::<DropFilesHeader>();
        let total_bytes = hdr_sz + units.len() * 2;
        let hdr = DropFilesHeader {
            p_files: hdr_sz as u32,
            pt_x: 0,
            pt_y: 0,
            f_nc: 0,
            f_wide: 1,
        };
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return false;
            }
            EmptyClipboard();
            let hmem = GlobalAlloc(GMEM_MOVEABLE, total_bytes);
            if hmem.is_null() {
                CloseClipboard();
                return false;
            }
            let ptr = GlobalLock(hmem) as *mut u8;
            if ptr.is_null() {
                GlobalFree(hmem);
                CloseClipboard();
                return false;
            }
            std::ptr::copy_nonoverlapping(
                &hdr as *const DropFilesHeader as *const u8,
                ptr,
                hdr_sz,
            );
            std::ptr::copy_nonoverlapping(
                units.as_ptr() as *const u8,
                ptr.add(hdr_sz),
                units.len() * 2,
            );
            GlobalUnlock(hmem);
            let ok = !SetClipboardData(CF_HDROP, hmem).is_null();
            if !ok {
                GlobalFree(hmem);
            }
            CloseClipboard();
            ok
        }
    }

    #[windows::core::implement(windows::Win32::System::Ole::IDropSource)]
    struct FileDropSource;

    impl windows::Win32::System::Ole::IDropSource_Impl for FileDropSource_Impl {
        fn QueryContinueDrag(
            &self,
            fescapepressed: windows::Win32::Foundation::BOOL,
            grfkeystate: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS,
        ) -> windows::core::HRESULT {
            if fescapepressed.as_bool() {
                return windows::Win32::Foundation::DRAGDROP_S_CANCEL;
            }
            if (grfkeystate.0 & windows::Win32::System::SystemServices::MK_LBUTTON.0) == 0 {
                return windows::Win32::Foundation::DRAGDROP_S_DROP;
            }
            windows::Win32::Foundation::S_OK
        }

        fn GiveFeedback(
            &self,
            _dweffect: windows::Win32::System::Ole::DROPEFFECT,
        ) -> windows::core::HRESULT {
            windows::Win32::Foundation::DRAGDROP_S_USEDEFAULTCURSORS
        }
    }

    pub fn start_file_drag_out(hwnd: HWND, path: &std::path::Path) -> bool {
        use windows::Win32::Foundation::{
            DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, HWND as WinHwnd,
        };
        use windows::Win32::System::Com::IDataObject;
        use windows::Win32::System::Ole::{
            DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DoDragDrop, IDropSource, OleInitialize,
            OleUninitialize,
        };
        use windows::Win32::UI::Shell::{ILFree, IShellFolder, SHBindToParent, SHParseDisplayName};
        use windows::core::{PCWSTR, Result as WinResult};

        struct OleGuard(bool);
        impl Drop for OleGuard {
            fn drop(&mut self) {
                if self.0 {
                    unsafe { OleUninitialize() };
                }
            }
        }

        let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let s = abs.to_string_lossy();
        let clean = s.strip_prefix(r"\\?\").unwrap_or(&s);
        let wpath = wide(clean);

        unsafe {
            let _ole = OleGuard(OleInitialize(None).is_ok());
            let mut pidl = std::ptr::null_mut();
            if SHParseDisplayName(PCWSTR(wpath.as_ptr()), None, &mut pidl, 0, None).is_err()
                || pidl.is_null()
            {
                return false;
            }
            let mut child_pidl = std::ptr::null_mut();
            let folder: WinResult<IShellFolder> = SHBindToParent(pidl, Some(&mut child_pidl));
            let ok = if let (Ok(folder), false) = (folder, child_pidl.is_null()) {
                let child_arr = [child_pidl as *const _];
                let data_obj: WinResult<IDataObject> =
                    folder.GetUIObjectOf(WinHwnd(hwnd), &child_arr, None);
                if let Ok(data_obj) = data_obj {
                    let source: IDropSource = FileDropSource.into();
                    let mut effect = DROPEFFECT(0);
                    let hr = DoDragDrop(
                        &data_obj,
                        &source,
                        DROPEFFECT_COPY | DROPEFFECT_LINK,
                        &mut effect,
                    );
                    hr == DRAGDROP_S_DROP || hr == DRAGDROP_S_CANCEL
                } else {
                    false
                }
            } else {
                false
            };
            ILFree(Some(pidl));
            ok
        }
    }

    pub fn capture_fullscreen_png() -> Result<(PathBuf, bool), String> {
        unsafe {
            let w = GetSystemMetrics(SM_CXSCREEN);
            let h = GetSystemMetrics(SM_CYSCREEN);
            if w <= 0 || h <= 0 {
                return Err("Invalid screen dimensions".into());
            }
            let screen_dc = GetDC(std::ptr::null_mut());
            if screen_dc.is_null() {
                return Err("Failed to acquire screen DC".into());
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                ReleaseDC(std::ptr::null_mut(), screen_dc);
                return Err("Failed to create memory DC".into());
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [std::mem::zeroed()],
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if dib.is_null() || bits.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(std::ptr::null_mut(), screen_dc);
                return Err("Failed to create capture bitmap".into());
            }
            let old = SelectObject(mem_dc, dib);
            let ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, 0, 0, SRCCOPY);
            let byte_len = (w as usize) * (h as usize) * 4;
            let bgra = if ok != 0 {
                std::slice::from_raw_parts(bits as *const u8, byte_len).to_vec()
            } else {
                Vec::new()
            };
            SelectObject(mem_dc, old);
            DeleteObject(dib);
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);

            if bgra.is_empty() {
                return Err("Screen capture failed".into());
            }

            let mut rgba = Vec::with_capacity(bgra.len());
            for px in bgra.chunks_exact(4) {
                rgba.push(px[2]);
                rgba.push(px[1]);
                rgba.push(px[0]);
                rgba.push(255);
            }

            let pictures = std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join("Pictures")
                .join("Lunare");
            std::fs::create_dir_all(&pictures).map_err(|e| e.to_string())?;
            let now = local_time();
            let path = pictures.join(format!(
                "Lunare-{:04}{:02}{:02}-{:02}{:02}{:02}.png",
                now.year, now.month, now.day, now.hour, now.minute, now.second
            ));
            image::save_buffer(&path, &rgba, w as u32, h as u32, image::ColorType::Rgba8)
                .map_err(|e| e.to_string())?;

            let copied = copy_bgra_to_clipboard(w, h, &bgra);
            Ok((path, copied))
        }
    }

    unsafe fn copy_bgra_to_clipboard(w: i32, h: i32, top_down_bgra: &[u8]) -> bool {
        let header_size = std::mem::size_of::<BITMAPINFOHEADER>();
        let stride = (w as usize) * 4;
        let total = header_size + top_down_bgra.len();
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return false;
            }
            EmptyClipboard();
            let hmem = GlobalAlloc(GMEM_MOVEABLE, total);
            if hmem.is_null() {
                CloseClipboard();
                return false;
            }
            let ptr = GlobalLock(hmem) as *mut u8;
            if ptr.is_null() {
                GlobalFree(hmem);
                CloseClipboard();
                return false;
            }
            let hdr = BITMAPINFOHEADER {
                biSize: header_size as u32,
                biWidth: w,
                biHeight: h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: top_down_bgra.len() as u32,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            std::ptr::copy_nonoverlapping(&hdr as *const _ as *const u8, ptr, header_size);
            let dst = ptr.add(header_size);
            for row in 0..(h as usize) {
                let src_row = (h as usize - 1 - row) * stride;
                std::ptr::copy_nonoverlapping(
                    top_down_bgra.as_ptr().add(src_row),
                    dst.add(row * stride),
                    stride,
                );
            }
            GlobalUnlock(hmem);
            let ok = !SetClipboardData(CF_DIB, hmem).is_null();
            if !ok {
                GlobalFree(hmem);
            }
            CloseClipboard();
            ok
        }
    }

    const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const STARTUP_APPROVED_SUBKEY: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    fn read_reg_string(subkey: &str, value_name: &str) -> Option<String> {
        let k = wide(subkey);
        let v = wide(value_name);
        unsafe {
            let mut hkey: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, k.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
                return None;
            }
            let mut buf = [0u16; 520];
            let mut blen = (buf.len() * 2) as u32;
            let mut ty = 0u32;
            let ok = RegQueryValueExW(
                hkey,
                v.as_ptr(),
                std::ptr::null(),
                &mut ty,
                buf.as_mut_ptr() as *mut u8,
                &mut blen,
            ) == 0
                && ty == REG_SZ;
            RegCloseKey(hkey);
            if !ok {
                return None;
            }
            let chars = (blen as usize / 2).min(buf.len());
            Some(
                String::from_utf16_lossy(&buf[..chars])
                    .trim_end_matches('\0')
                    .to_string(),
            )
        }
    }

    fn is_startup_approved_disabled(value_name: &str) -> bool {
        let k = wide(STARTUP_APPROVED_SUBKEY);
        let v = wide(value_name);
        unsafe {
            let mut hkey: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, k.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
                return false;
            }
            let mut buf = [0u8; 16];
            let mut blen = buf.len() as u32;
            let mut ty = 0u32;
            let ok = RegQueryValueExW(
                hkey,
                v.as_ptr(),
                std::ptr::null(),
                &mut ty,
                buf.as_mut_ptr(),
                &mut blen,
            ) == 0
                && blen >= 1;
            RegCloseKey(hkey);
            // Windows Task Manager disables startup items by setting byte 0 to 0x03 (or odd flag)
            ok && (buf[0] & 0x01) != 0
        }
    }

    fn expected_autostart_cmd() -> Option<String> {
        let exe = std::env::current_exe().ok()?;
        let s = exe.to_string_lossy();
        let clean = s.strip_prefix(r"\\?\").unwrap_or(&s);
        Some(format!("\"{clean}\" --background"))
    }

    pub fn is_autostart_enabled() -> bool {
        let Some(val) = read_reg_string(RUN_SUBKEY, "LunaLand") else {
            return false;
        };
        if val.trim().is_empty() || is_startup_approved_disabled("LunaLand") {
            return false;
        }
        // Verify the registered executable still exists on disk
        let trimmed = val.trim();
        let exe_part = if let Some(rest) = trimmed.strip_prefix('"') {
            rest.split('"').next().unwrap_or("")
        } else {
            trimmed.split_whitespace().next().unwrap_or("")
        };
        !exe_part.is_empty() && std::path::Path::new(exe_part).is_file()
    }

    pub fn set_autostart_enabled(enable: bool) -> bool {
        let run_k = wide(RUN_SUBKEY);
        let val_name = wide("LunaLand");
        let approved_k = wide(STARTUP_APPROVED_SUBKEY);

        unsafe {
            let mut hrun: HKEY = std::ptr::null_mut();
            let mut disp = 0u32;
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                run_k.as_ptr(),
                0,
                std::ptr::null(),
                0,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut hrun,
                &mut disp,
            ) != 0
            {
                return false;
            }
            // Clean legacy startup keys so nothing conflicts
            let legacy1 = wide("LunareDynamicIsland");
            let legacy2 = wide("ReyLand");
            let _ = RegDeleteValueW(hrun, legacy1.as_ptr());
            let _ = RegDeleteValueW(hrun, legacy2.as_ptr());

            let ok = if enable {
                let Some(cmd) = expected_autostart_cmd() else {
                    RegCloseKey(hrun);
                    return false;
                };
                let cmd_w = wide(&cmd);
                let res = RegSetValueExW(
                    hrun,
                    val_name.as_ptr(),
                    0,
                    REG_SZ,
                    cmd_w.as_ptr() as *const u8,
                    (cmd_w.len() * 2) as u32,
                ) == 0;
                if res {
                    // Ensure Windows StartupApproved\Run marks LunaLand enabled (0x02)
                    let mut happ: HKEY = std::ptr::null_mut();
                    let mut disp2 = 0u32;
                    if RegCreateKeyExW(
                        HKEY_CURRENT_USER,
                        approved_k.as_ptr(),
                        0,
                        std::ptr::null(),
                        0,
                        KEY_SET_VALUE,
                        std::ptr::null(),
                        &mut happ,
                        &mut disp2,
                    ) == 0
                    {
                        let enabled_blob: [u8; 12] = [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
                        let _ = RegSetValueExW(
                            happ,
                            val_name.as_ptr(),
                            0,
                            REG_BINARY,
                            enabled_blob.as_ptr(),
                            enabled_blob.len() as u32,
                        );
                        let _ = RegDeleteValueW(happ, legacy2.as_ptr());
                        RegCloseKey(happ);
                    }
                }
                res
            } else {
                let st = RegDeleteValueW(hrun, val_name.as_ptr());
                st == 0 || st == 2 // ERROR_FILE_NOT_FOUND
            };
            RegCloseKey(hrun);
            ok
        }
    }

    pub fn sync_autostart_entry(enabled: bool) {
        if enabled {
            let expected = expected_autostart_cmd();
            let current = read_reg_string(RUN_SUBKEY, "LunaLand");
            if current != expected || is_startup_approved_disabled("LunaLand") {
                let _ = set_autostart_enabled(true);
            }
        } else if is_autostart_enabled() {
            let _ = set_autostart_enabled(false);
        }
    }

    pub fn pick_open_files(owner: HWND, title: &str, filters: &[(&str, &str)], multi: bool) -> Vec<PathBuf> {
        let mut filter_w: Vec<u16> = Vec::new();
        for (label, pat) in filters {
            filter_w.extend(label.encode_utf16());
            filter_w.push(0);
            filter_w.extend(pat.encode_utf16());
            filter_w.push(0);
        }
        filter_w.push(0);

        let title_w = wide(title);
        let mut buf = vec![0u16; 32768];
        let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = owner;
        ofn.lpstrFilter = filter_w.as_ptr();
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        ofn.lpstrTitle = title_w.as_ptr();
        ofn.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
            | if multi { OFN_ALLOWMULTISELECT } else { 0 };

        if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
            return Vec::new();
        }
        let mut parts: Vec<String> = Vec::new();
        let mut start = 0;
        while start < buf.len() {
            let mut end = start;
            while end < buf.len() && buf[end] != 0 {
                end += 1;
            }
            if end == start {
                break;
            }
            parts.push(String::from_utf16_lossy(&buf[start..end]));
            start = end + 1;
        }
        if parts.is_empty() {
            Vec::new()
        } else if parts.len() == 1 {
            vec![PathBuf::from(&parts[0])]
        } else {
            let dir = PathBuf::from(&parts[0]);
            parts[1..].iter().map(|name| dir.join(name)).collect()
        }
    }

    pub(crate) fn sanitize_save_filename(raw: &str) -> String {
        let mut out = String::with_capacity(raw.len());
        for ch in raw.chars() {
            if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                out.push('_');
            } else {
                out.push(ch);
            }
        }
        let trimmed = out.trim().trim_end_matches(['.', ' ']);
        if trimmed.is_empty() {
            "file".to_string()
        } else {
            trimmed.to_string()
        }
    }

    pub fn pick_save_file(owner: HWND, title: &str, default_name: &str, filters: &[(&str, &str)]) -> Option<PathBuf> {
        let mut filter_w: Vec<u16> = Vec::new();
        for (label, pat) in filters {
            filter_w.extend(label.encode_utf16());
            filter_w.push(0);
            filter_w.extend(pat.encode_utf16());
            filter_w.push(0);
        }
        filter_w.push(0);

        let title_w = wide(title);
        let safe_default = sanitize_save_filename(default_name);
        let mut buf = vec![0u16; 4096];
        for (i, ch) in safe_default.encode_utf16().take(buf.len() - 1).enumerate() {
            buf[i] = ch;
        }
        let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = owner;
        ofn.lpstrFilter = filter_w.as_ptr();
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        ofn.lpstrTitle = title_w.as_ptr();
        ofn.Flags = OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR;

        if unsafe { GetSaveFileNameW(&mut ofn) } == 0 {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
    }

    pub fn is_public_firewall_allowed() -> bool {
        let Ok(exe) = std::env::current_exe() else {
            return true;
        };
        let exe_low = exe.to_string_lossy().to_ascii_lowercase();
        let Ok(out) = std::process::Command::new("reg")
            .args([
                "query",
                r"HKLM\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules",
            ])
            .creation_flags(0x08000000)
            .output()
        else {
            return true;
        };
        if !out.status.success() {
            return true;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let mut tcp_ok = false;
        let mut udp_ok = false;
        for line in text.lines() {
            let low = line.to_ascii_lowercase();
            if !low.contains("action=allow") || !low.contains("active=true") || !low.contains("dir=in") {
                continue;
            }
            let covers_public = low.contains("profile=public") || !low.contains("profile=");
            if !covers_public {
                continue;
            }
            let matches_app = low.contains(&format!("app={exe_low}|"))
                || low.ends_with(&format!("app={exe_low}"));
            if !matches_app {
                continue;
            }
            if !low.contains("protocol=") {
                tcp_ok = true;
                udp_ok = true;
            } else if low.contains("protocol=6") {
                tcp_ok = true;
            } else if low.contains("protocol=17") {
                udp_ok = true;
            }
        }
        tcp_ok && udp_ok
    }

    pub fn request_public_firewall_allow() -> bool {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let exe_s = exe.to_string_lossy();
        let params = format!(
            "/c netsh advfirewall firewall delete rule name=\"Luna Land (Offline Transfer)\" >nul 2>&1 & netsh advfirewall firewall delete rule name=\"Luna Land Transfer\" >nul 2>&1 & netsh advfirewall firewall add rule name=\"Luna Land Transfer\" dir=in action=allow program=\"{exe_s}\" profile=any protocol=any enable=yes"
        );
        let verb = wide("runas");
        let file = wide("cmd.exe");
        let args = wide(&params);
        let res = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                args.as_ptr(),
                std::ptr::null(),
                SW_HIDE,
            )
        };
        (res as isize) > 32
    }

    fn fallback_font_faces(ch: char) -> &'static [&'static str] {
        let cp = ch as u32;
        match cp {
            0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => {
                &["Malgun Gothic", "Microsoft YaHei UI", "Segoe UI"]
            }
            0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF65..=0xFF9F => {
                &["Yu Gothic UI", "Meiryo UI", "Microsoft YaHei UI", "Segoe UI"]
            }
            0x2E80..=0x303F | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFF64 => {
                &["Microsoft YaHei UI", "Yu Gothic UI", "Malgun Gothic", "SimSun"]
            }
            0x0E00..=0x0E7F => &["Leelawadee UI", "Tahoma", "Segoe UI"],
            0x0900..=0x0D7F => &["Nirmala UI", "Segoe UI"],
            _ => &["Segoe UI", "Microsoft YaHei UI", "Segoe UI Symbol"],
        }
    }

    pub fn rasterize_system_glyph(ch: char, px_size: f32, weight: u16) -> Option<SystemGlyph> {
        let code = ch as u32;
        if code > 0xFFFF {
            return None;
        }
        let h_px = -(px_size.round().clamp(8.0, 96.0) as i32);
        let fw = weight.clamp(400, 700) as i32;
        let mat = MAT2 {
            eM11: FIXED { fract: 0, value: 1 },
            eM12: FIXED { fract: 0, value: 0 },
            eM21: FIXED { fract: 0, value: 0 },
            eM22: FIXED { fract: 0, value: 1 },
        };

        unsafe {
            let hdc = CreateCompatibleDC(std::ptr::null_mut());
            if hdc.is_null() {
                return None;
            }
            let u16_ch = [code as u16];
            for &face in fallback_font_faces(ch) {
                let face_w = wide(face);
                let hfont = CreateFontW(
                    h_px,
                    0,
                    0,
                    0,
                    fw,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    OUT_TT_PRECIS as u32,
                    CLIP_DEFAULT_PRECIS as u32,
                    ANTIALIASED_QUALITY as u32,
                    0,
                    face_w.as_ptr(),
                );
                if hfont.is_null() {
                    continue;
                }
                let prev_obj = SelectObject(hdc, hfont);
                let mut glyph_idx = [0xFFFFu16; 1];
                let ok_idx = GetGlyphIndicesW(
                    hdc,
                    u16_ch.as_ptr(),
                    1,
                    glyph_idx.as_mut_ptr(),
                    GGI_MARK_NONEXISTING_GLYPHS,
                );
                let gdi_err = GDI_ERROR as u32;
                if ok_idx == gdi_err || glyph_idx[0] == 0xFFFF {
                    SelectObject(hdc, prev_obj);
                    DeleteObject(hfont);
                    continue;
                }

                let mut gm: GLYPHMETRICS = std::mem::zeroed();
                let need = GetGlyphOutlineW(
                    hdc,
                    code,
                    GGO_GRAY8_BITMAP,
                    &mut gm,
                    0,
                    std::ptr::null_mut(),
                    &mat,
                );
                if need == gdi_err {
                    SelectObject(hdc, prev_obj);
                    DeleteObject(hfont);
                    continue;
                }

                let gw = gm.gmBlackBoxX as usize;
                let gh = gm.gmBlackBoxY as usize;
                let mut bitmap = Vec::new();
                if need > 0 && gw > 0 && gh > 0 {
                    let mut raw = vec![0u8; need as usize];
                    let got = GetGlyphOutlineW(
                        hdc,
                        code,
                        GGO_GRAY8_BITMAP,
                        &mut gm,
                        need,
                        raw.as_mut_ptr() as *mut c_void,
                        &mat,
                    );
                    if got != gdi_err {
                        let stride = (gw + 3) & !3;
                        bitmap.resize(gw * gh, 0);
                        for row in 0..gh {
                            let src_off = row * stride;
                            let dst_off = row * gw;
                            if src_off + gw <= raw.len() {
                                for col in 0..gw {
                                    let v = raw[src_off + col] as u16;
                                    bitmap[dst_off + col] = ((v * 255 + 32) / 64).min(255) as u8;
                                }
                            }
                        }
                    }
                }

                SelectObject(hdc, prev_obj);
                DeleteObject(hfont);
                DeleteDC(hdc);

                return Some(SystemGlyph {
                    xmin: gm.gmptGlyphOrigin.x,
                    ymin: gm.gmptGlyphOrigin.y - gh as i32,
                    width: gw,
                    height: gh,
                    advance_width: gm.gmCellIncX as f32,
                    bitmap,
                });
            }
            DeleteDC(hdc);
            None
        }
    }
}

#[cfg(windows)]
#[allow(unused_imports)]
pub use imp::{
    are_popups_suppressed, battery_status, capture_fullscreen_png, clipboard_get_text,
    clipboard_set_files,
    clipboard_set_text, enumerate_monitors, is_autostart_enabled, is_fullscreen_app_active,
    is_public_firewall_allowed, is_top_edge_covered, local_time, lock_workstation, memory_metrics,
    monitor_dpi_scale, pick_open_files, pick_save_file, ping_host, query_privacy_usage,
    rasterize_system_glyph, request_public_firewall_allow, resolve_target_monitor, restart_system,
    sample_system_stats, send_ctrl_v, send_snip_hotkey, send_vk, set_autostart_enabled,
    shell_open, shutdown_system, sleep_system, start_file_drag_out, suppress_legacy_osd_window,
    suppress_osd_hwnd, sync_autostart_entry, trim_working_set, wide,
};

#[cfg(not(windows))]
pub fn are_popups_suppressed() -> bool {
    false
}
#[cfg(not(windows))]
pub fn memory_metrics() -> MemoryMetrics {
    MemoryMetrics::default()
}
#[cfg(not(windows))]
pub fn trim_working_set() {}
#[cfg(not(windows))]
pub fn battery_status() -> (Option<u8>, bool) {
    (None, false)
}
#[cfg(not(windows))]
pub fn shell_open(_target: &str) -> bool {
    false
}
#[cfg(not(windows))]
pub fn clipboard_set_files(_paths: &[std::path::PathBuf]) -> bool {
    false
}
#[cfg(not(windows))]
pub fn start_file_drag_out(_hwnd: *mut std::ffi::c_void, _path: &std::path::Path) -> bool {
    false
}
#[cfg(not(windows))]
pub fn send_vk(_vk: u8) {}
#[cfg(not(windows))]
pub fn local_time() -> LocalTime {
    LocalTime::default()
}
#[cfg(not(windows))]
pub fn utc_time() -> LocalTime {
    LocalTime::default()
}
#[cfg(not(windows))]
pub fn is_public_firewall_allowed() -> bool {
    true
}
#[cfg(not(windows))]
pub fn request_public_firewall_allow() -> bool {
    true
}
#[cfg(not(windows))]
pub fn rasterize_system_glyph(_ch: char, _px_size: f32, _weight: u16) -> Option<SystemGlyph> {
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::imp::is_windows_shell_overlay_class;

    #[test]
    fn alt_tab_and_shell_overlays_never_trigger_fullscreen_hide() {
        for cls in [
            "XamlExplorerHostIslandWindow",
            "MultitaskingViewFrame",
            "TaskSwitcherWnd",
            "ForegroundStaging",
            "Windows.UI.Core.CoreWindow",
            "Shell_TrayWnd",
            "Progman",
        ] {
            assert!(is_windows_shell_overlay_class(cls), "expected shell overlay: {cls}");
        }
        for app_cls in ["Chrome_WidgetWin_1", "UnrealWindow", "UnityWndClass", "SDL_app", "CabinetWClass"] {
            assert!(!is_windows_shell_overlay_class(app_cls), "real app should not be shell overlay: {app_cls}");
        }
    }

    #[test]
    fn system_glyph_fallback_renders_mandarin_japanese_korean_cyrillic() {
        for ch in ['你', '好', '夜', 'の', '한', 'Д'] {
            let g = super::rasterize_system_glyph(ch, 16.0, 700)
                .unwrap_or_else(|| panic!("expected system fallback glyph for '{ch}'"));
            assert!(g.width > 0 && g.height > 0, "empty bitmap for '{ch}'");
            assert!(g.advance_width >= 6.0, "invalid advance for '{ch}'");
            assert!(g.bitmap.iter().any(|&v| v > 128), "blank pixels for '{ch}'");
        }
    }

    #[test]
    fn sanitize_save_filename_strips_windows_illegal_chars() {
        use super::imp::sanitize_save_filename;
        assert_eq!(sanitize_save_filename("report: 2026/05?.pdf"), "report_ 2026_05_.pdf");
        assert_eq!(sanitize_save_filename("  hello*world.txt. "), "hello_world.txt");
        assert_eq!(sanitize_save_filename("...   "), "file");
    }
}
