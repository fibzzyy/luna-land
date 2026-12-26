#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub is_bluetooth: bool,
    pub battery_pct: Option<u8>,
}

#[cfg(windows)]
mod imp {
    use super::AudioOutputDevice;
    use std::ffi::c_void;
    use windows::Win32::Devices::FunctionDiscovery::{
        PKEY_Device_DeviceDesc, PKEY_Device_FriendlyName,
    };
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{
        DEVICE_STATE_ACTIVE, ERole, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture,
        eCommunications, eConsole, eMultimedia, eRender,
    };
    use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        STGM_READ,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};
    use windows::core::{GUID, HRESULT, PCWSTR};

    // Standard Windows PolicyConfigClient COM interface used by native Windows audio switchers.
    const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

    // PKEY_Device_EnumeratorName = {A45C254E-DF1C-4EFD-8020-67D146A850E0}, 24
    const PKEY_ENUMERATOR_NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 24,
    };

    // DEVPKEY_Device_ContainerId = {8C7ED206-3F8A-4827-B3AB-AE9E1FAEFC6C}, 2
    const PKEY_CONTAINER_ID: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c),
        pid: 2,
    };

    #[repr(C)]
    struct IUnknownVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
    }

    #[repr(C)]
    struct IPolicyConfigVtbl {
        base: IUnknownVtbl,
        _methods: [usize; 10], // slots 3..=12
        set_default_endpoint: unsafe extern "system" fn(*mut c_void, *const u16, ERole) -> HRESULT,
    }

    #[repr(C)]
    struct IPolicyConfigRaw {
        vtbl: *const IPolicyConfigVtbl,
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        #[link_name = "CoCreateInstance"]
        fn CoCreateInstanceRaw(
            rclsid: *const GUID,
            p_unk_outer: *mut c_void,
            dw_cls_context: u32,
            riid: *const GUID,
            ppv: *mut *mut c_void,
        ) -> HRESULT;
    }

    fn ensure_com() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
    }

    unsafe fn prop_to_string(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
        let mut pv = unsafe { store.GetValue(key).ok()? };
        let s = pv.to_string();
        unsafe {
            let _ = PropVariantClear(&mut pv);
        }
        let trimmed = s.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    }

    fn looks_like_bluetooth(name: &str, enumerator: &str, id: &str) -> bool {
        let n = name.to_ascii_lowercase();
        let e = enumerator.to_ascii_lowercase();
        let i = id.to_ascii_lowercase();
        e.contains("bthenum")
            || e.contains("bthhf")
            || e.contains("btha2dp")
            || e.contains("bluetooth")
            || i.contains("bthenum")
            || n.contains("airpods")
            || n.contains("buds")
            || n.contains("bluetooth")
            || n.contains("hands-free")
            || n.contains("tws")
            || n.contains("wh-1000")
            || n.contains("wf-1000")
            || n.contains("sony")
            || n.contains("jbl")
            || n.contains("anker")
            || n.contains("soundcore")
            || n.contains("qcy")
            || n.contains("baseus")
            || n.contains("edifier")
            || n.contains("marshall")
            || n.contains("beats")
            || n.contains("bose")
    }

    fn clean_device_display_name(raw: &str) -> String {
        let t = raw.trim();
        // Convert "Headphones (AirPods Pro Stereo)" -> "AirPods Pro" when helpful, or keep readable
        if let (Some(a), Some(b)) = (t.find('('), t.rfind(')')) {
            if b > a + 2 {
                let inner = t[a + 1..b].trim();
                let prefix = t[..a].trim().to_ascii_lowercase();
                if matches!(
                    prefix.as_str(),
                    "headphones" | "headset" | "speakers" | "earphones" | "hands-free ag audio"
                ) && !inner.is_empty()
                {
                    let cleaned = inner
                        .trim_end_matches(" Stereo")
                        .trim_end_matches(" Hands-Free AG Audio")
                        .trim_end_matches(" Hands-Free")
                        .trim();
                    if !cleaned.is_empty() {
                        return cleaned.to_string();
                    }
                }
            }
        }
        t.to_string()
    }

    fn read_bt_battery_from_registry(container_id: Option<&str>, dev_name: &str) -> Option<u8> {
        // Lightweight PnP registry lookup for Bluetooth Hands-Free / Battery property
        // under HKLM\SYSTEM\CurrentControlSet\Enum\BTHENUM\<id>\<inst>\Properties\{104EA319-6EE2-4701-BD47-8DDBF425BBE5}\0002
        use windows_sys::Win32::System::Registry::{
            HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_BINARY, REG_DWORD, RegCloseKey, RegEnumKeyExW,
            RegOpenKeyExW, RegQueryValueExW,
        };

        fn wide_z(s: &str) -> Vec<u16> {
            s.encode_utf16().chain([0]).collect()
        }

        let needle_cid = container_id
            .map(|c| c.trim_matches(['{', '}']).to_ascii_lowercase())
            .filter(|c| c.len() >= 16);
        let needle_name = dev_name.to_ascii_lowercase();
        let root_path = wide_z(r"SYSTEM\CurrentControlSet\Enum\BTHENUM");

        unsafe {
            let mut hroot: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(HKEY_LOCAL_MACHINE, root_path.as_ptr(), 0, KEY_READ, &mut hroot) != 0 {
                return None;
            }
            let mut found: Option<u8> = None;
            let mut idx1 = 0u32;
            let mut sub1 = [0u16; 256];
            loop {
                let mut len1 = sub1.len() as u32;
                if RegEnumKeyExW(
                    hroot,
                    idx1,
                    sub1.as_mut_ptr(),
                    &mut len1,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                ) != 0
                {
                    break;
                }
                idx1 += 1;
                if idx1 > 64 {
                    break;
                }
                let mut hdev: HKEY = std::ptr::null_mut();
                if RegOpenKeyExW(hroot, sub1.as_ptr(), 0, KEY_READ, &mut hdev) != 0 {
                    continue;
                }
                let mut idx2 = 0u32;
                let mut sub2 = [0u16; 256];
                loop {
                    let mut len2 = sub2.len() as u32;
                    if RegEnumKeyExW(
                        hdev,
                        idx2,
                        sub2.as_mut_ptr(),
                        &mut len2,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                    ) != 0
                    {
                        break;
                    }
                    idx2 += 1;
                    if idx2 > 32 {
                        break;
                    }
                    let mut hinst: HKEY = std::ptr::null_mut();
                    if RegOpenKeyExW(hdev, sub2.as_ptr(), 0, KEY_READ, &mut hinst) != 0 {
                        continue;
                    }
                    let mut matched = false;
                    if let Some(ref cid) = needle_cid {
                        let k = wide_z("ContainerID");
                        let mut buf = [0u16; 128];
                        let mut blen = (buf.len() * 2) as u32;
                        let mut ty = 0u32;
                        if RegQueryValueExW(
                            hinst,
                            k.as_ptr(),
                            std::ptr::null(),
                            &mut ty,
                            buf.as_mut_ptr() as *mut u8,
                            &mut blen,
                        ) == 0
                        {
                            let s = String::from_utf16_lossy(&buf[..(blen as usize / 2).min(buf.len())])
                                .trim_matches(['\0', '{', '}'])
                                .to_ascii_lowercase();
                            if s == *cid {
                                matched = true;
                            }
                        }
                    }
                    if !matched && !needle_name.is_empty() {
                        let k = wide_z("FriendlyName");
                        let mut buf = [0u16; 256];
                        let mut blen = (buf.len() * 2) as u32;
                        let mut ty = 0u32;
                        if RegQueryValueExW(
                            hinst,
                            k.as_ptr(),
                            std::ptr::null(),
                            &mut ty,
                            buf.as_mut_ptr() as *mut u8,
                            &mut blen,
                        ) == 0
                        {
                            let s = String::from_utf16_lossy(&buf[..(blen as usize / 2).min(buf.len())])
                                .trim_end_matches('\0')
                                .to_ascii_lowercase();
                            if !s.is_empty() && (s.contains(&needle_name) || needle_name.contains(&s)) {
                                matched = true;
                            }
                        }
                    }
                    if matched {
                        let batt_sub = wide_z(r"Properties\{104EA319-6EE2-4701-BD47-8DDBF425BBE5}\0002");
                        let mut hprop: HKEY = std::ptr::null_mut();
                        if RegOpenKeyExW(hinst, batt_sub.as_ptr(), 0, KEY_READ, &mut hprop) == 0 {
                            let mut val = [0u8; 8];
                            let mut vlen = val.len() as u32;
                            let mut ty = 0u32;
                            if RegQueryValueExW(
                                hprop,
                                std::ptr::null(),
                                std::ptr::null(),
                                &mut ty,
                                val.as_mut_ptr(),
                                &mut vlen,
                            ) == 0
                                && vlen >= 1
                            {
                                let pct = if ty == REG_DWORD && vlen >= 4 {
                                    u32::from_le_bytes([val[0], val[1], val[2], val[3]])
                                } else if ty == REG_BINARY || vlen >= 1 {
                                    val[0] as u32
                                } else {
                                    255
                                };
                                if pct <= 100 {
                                    found = Some(pct as u8);
                                }
                            }
                            RegCloseKey(hprop);
                        }
                    }
                    RegCloseKey(hinst);
                    if found.is_some() {
                        break;
                    }
                }
                RegCloseKey(hdev);
                if found.is_some() {
                    break;
                }
            }
            RegCloseKey(hroot);
            found
        }
    }

    unsafe fn inspect_render_device(
        device: &IMMDevice,
        default_id: Option<&str>,
        query_battery: bool,
    ) -> Option<AudioOutputDevice> {
        let id_pwstr = unsafe { device.GetId().ok()? };
        let id = unsafe { id_pwstr.to_string().unwrap_or_default() };
        unsafe { CoTaskMemFree(Some(id_pwstr.0 as *const c_void)) };
        if id.is_empty() {
            return None;
        }
        let store = unsafe { device.OpenPropertyStore(STGM_READ).ok()? };
        let raw_name = unsafe {
            prop_to_string(&store, &PKEY_Device_FriendlyName)
                .or_else(|| prop_to_string(&store, &PKEY_Device_DeviceDesc))
                .unwrap_or_else(|| "Audio Output".to_string())
        };
        let enumerator = unsafe { prop_to_string(&store, &PKEY_ENUMERATOR_NAME).unwrap_or_default() };
        let container_id = unsafe { prop_to_string(&store, &PKEY_CONTAINER_ID) };
        let is_bluetooth = looks_like_bluetooth(&raw_name, &enumerator, &id);
        let name = clean_device_display_name(&raw_name);
        let battery_pct = if is_bluetooth && query_battery {
            read_bt_battery_from_registry(container_id.as_deref(), &name)
        } else {
            None
        };
        Some(AudioOutputDevice {
            is_default: default_id.is_some_and(|d| d == id),
            id,
            name,
            is_bluetooth,
            battery_pct,
        })
    }

    pub fn current_default_audio_output() -> Option<AudioOutputDevice> {
        ensure_com();
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let dev = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            let id_pwstr = dev.GetId().ok()?;
            let id = id_pwstr.to_string().unwrap_or_default();
            CoTaskMemFree(Some(id_pwstr.0 as *const c_void));
            inspect_render_device(&dev, Some(&id), true)
        }
    }

    pub fn list_audio_outputs() -> Vec<AudioOutputDevice> {
        ensure_com();
        unsafe {
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return Vec::new();
            };
            let default_id = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()
                .and_then(|d| {
                    let p = d.GetId().ok()?;
                    let s = p.to_string().ok();
                    CoTaskMemFree(Some(p.0 as *const c_void));
                    s
                });
            let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
                return Vec::new();
            };
            let count = collection.GetCount().unwrap_or(0).min(16);
            let mut out = Vec::with_capacity(count as usize);
            for i in 0..count {
                if let Ok(dev) = collection.Item(i) {
                    if let Some(item) = inspect_render_device(&dev, default_id.as_deref(), true) {
                        out.push(item);
                    }
                }
            }
            out.sort_by(|a, b| b.is_default.cmp(&a.is_default).then_with(|| a.name.cmp(&b.name)));
            out
        }
    }

    pub fn set_default_audio_output(device_id: &str) -> bool {
        if device_id.is_empty() {
            return false;
        }
        ensure_com();
        let wide_id: Vec<u16> = device_id.encode_utf16().chain([0]).collect();
        unsafe {
            let mut raw: *mut c_void = std::ptr::null_mut();
            let hr = CoCreateInstanceRaw(
                &CLSID_POLICY_CONFIG,
                std::ptr::null_mut(),
                CLSCTX_ALL.0,
                &IID_POLICY_CONFIG,
                &mut raw,
            );
            if hr.is_err() || raw.is_null() {
                return false;
            }
            let pc = raw as *mut IPolicyConfigRaw;
            let vtbl = (*pc).vtbl;
            let r1 = ((*vtbl).set_default_endpoint)(raw, PCWSTR(wide_id.as_ptr()).0, eConsole);
            let _ = ((*vtbl).set_default_endpoint)(raw, PCWSTR(wide_id.as_ptr()).0, eMultimedia);
            let _ = ((*vtbl).set_default_endpoint)(raw, PCWSTR(wide_id.as_ptr()).0, eCommunications);
            ((*vtbl).base.release)(raw);
            r1.is_ok()
        }
    }

    pub fn set_mic_mute(mute: bool) -> Result<bool, String> {
        ensure_com();
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| format!("Audio enumerator error: {e}"))?;
            let collection = enumerator
                .EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)
                .map_err(|e| format!("Enum endpoints error: {e}"))?;
            let count = collection.GetCount().unwrap_or(0);
            if count == 0 {
                return Ok(false);
            }
            for i in 0..count {
                if let Ok(device) = collection.Item(i) {
                    if let Ok(vol) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                        let _ = vol.SetMute(mute, std::ptr::null());
                    }
                }
            }
            Ok(true)
        }
    }

    pub fn is_mic_muted() -> Option<bool> {
        ensure_com();
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let collection = enumerator
                .EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)
                .ok()?;
            let count = collection.GetCount().ok()?;
            if count == 0 {
                return None;
            }
            let mut any_active = false;
            let mut all_muted = true;
            for i in 0..count {
                if let Ok(device) = collection.Item(i) {
                    if let Ok(vol) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                        if let Ok(muted) = vol.GetMute() {
                            any_active = true;
                            if !muted.as_bool() {
                                all_muted = false;
                            }
                        }
                    }
                }
            }
            any_active.then_some(all_muted)
        }
    }

    fn default_render_volume() -> Option<IAudioEndpointVolume> {
        ensure_com();
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
        }
    }

    pub fn get_master_volume() -> Option<(f32, bool)> {
        let vol = default_render_volume()?;
        unsafe {
            let level = vol.GetMasterVolumeLevelScalar().ok()?;
            let muted = vol.GetMute().ok()?.as_bool();
            Some((level.clamp(0.0, 1.0), muted))
        }
    }

    pub fn step_master_volume(delta: f32) -> Option<(f32, bool)> {
        let vol = default_render_volume()?;
        unsafe {
            let cur = vol.GetMasterVolumeLevelScalar().ok()?;
            let next = ((cur + delta) * 50.0).round() / 50.0;
            let next = next.clamp(0.0, 1.0);
            let _ = vol.SetMasterVolumeLevelScalar(next, std::ptr::null());
            let mut muted = vol.GetMute().ok().is_some_and(|b| b.as_bool());
            if delta > 0.0 && muted && next > 0.0 {
                let _ = vol.SetMute(false, std::ptr::null());
                muted = false;
            }
            Some((next, muted || next <= 0.001))
        }
    }

    pub fn toggle_master_mute() -> Option<(f32, bool)> {
        let vol = default_render_volume()?;
        unsafe {
            let cur_mute = vol.GetMute().ok()?.as_bool();
            let next_mute = !cur_mute;
            let _ = vol.SetMute(next_mute, std::ptr::null());
            let level = vol.GetMasterVolumeLevelScalar().unwrap_or(0.0).clamp(0.0, 1.0);
            Some((level, next_mute))
        }
    }
}

#[cfg(windows)]
pub use imp::{
    current_default_audio_output, get_master_volume, is_mic_muted, list_audio_outputs,
    set_default_audio_output, set_mic_mute, step_master_volume, toggle_master_mute,
};

#[cfg(not(windows))]
pub fn current_default_audio_output() -> Option<AudioOutputDevice> {
    None
}
#[cfg(not(windows))]
pub fn list_audio_outputs() -> Vec<AudioOutputDevice> {
    Vec::new()
}
#[cfg(not(windows))]
pub fn set_default_audio_output(_device_id: &str) -> bool {
    false
}
#[cfg(not(windows))]
pub fn set_mic_mute(_mute: bool) -> Result<bool, String> {
    Ok(false)
}
#[cfg(not(windows))]
pub fn is_mic_muted() -> Option<bool> {
    None
}
#[cfg(not(windows))]
pub fn get_master_volume() -> Option<(f32, bool)> {
    None
}
#[cfg(not(windows))]
pub fn step_master_volume(_delta: f32) -> Option<(f32, bool)> {
    None
}
#[cfg(not(windows))]
pub fn toggle_master_mute() -> Option<(f32, bool)> {
    None
}
