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
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize, STGM_READ,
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

    struct ComGuard(bool);

    impl ComGuard {
        fn acquire() -> Self {
            // Use STA so the UI thread is never poisoned into MTA (which breaks OLE DoDragDrop).
            // If a worker thread is already MTA, CoInitializeEx returns RPC_E_CHANGED_MODE (is_err)
            // and MMDevice APIs still work without touching its COM refcount.
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            Self(hr.is_ok())
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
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

    unsafe fn inspect_render_device(
        device: &IMMDevice,
        default_id: Option<&str>,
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
        let is_bluetooth = looks_like_bluetooth(&raw_name, &enumerator, &id);
        let name = clean_device_display_name(&raw_name);
        Some(AudioOutputDevice {
            is_default: default_id.is_some_and(|d| d == id),
            id,
            name,
            is_bluetooth,
            battery_pct: None,
        })
    }

    pub fn current_default_audio_output() -> Option<AudioOutputDevice> {
        let _com = ComGuard::acquire();
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let dev = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            let id_pwstr = dev.GetId().ok()?;
            let id = id_pwstr.to_string().unwrap_or_default();
            CoTaskMemFree(Some(id_pwstr.0 as *const c_void));
            inspect_render_device(&dev, Some(&id))
        }
    }

    pub fn list_audio_outputs() -> Vec<AudioOutputDevice> {
        let _com = ComGuard::acquire();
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
                    if let Some(item) = inspect_render_device(&dev, default_id.as_deref()) {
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
        let _com = ComGuard::acquire();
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
        let _com = ComGuard::acquire();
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
            let mut any_ok = false;
            for i in 0..count {
                if let Ok(device) = collection.Item(i) {
                    if let Ok(vol) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                        if vol.SetMute(mute, std::ptr::null()).is_ok() {
                            any_ok = true;
                        }
                    }
                }
            }
            Ok(any_ok)
        }
    }

    pub fn is_mic_muted() -> Option<bool> {
        let _com = ComGuard::acquire();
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
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
        }
    }

    pub fn get_master_volume() -> Option<(f32, bool)> {
        let _com = ComGuard::acquire();
        let vol = default_render_volume()?;
        unsafe {
            let level = vol.GetMasterVolumeLevelScalar().ok()?;
            let muted = vol.GetMute().ok()?.as_bool();
            Some((level.clamp(0.0, 1.0), muted))
        }
    }

    pub fn step_master_volume(delta: f32) -> Option<(f32, bool)> {
        if !delta.is_finite() {
            return None;
        }
        let _com = ComGuard::acquire();
        let vol = default_render_volume()?;
        unsafe {
            let cur = vol.GetMasterVolumeLevelScalar().ok()?;
            let next = ((cur + delta) * 50.0).round() / 50.0;
            let next = next.clamp(0.0, 1.0);
            vol.SetMasterVolumeLevelScalar(next, std::ptr::null()).ok()?;
            let mut muted = vol.GetMute().ok().is_some_and(|b| b.as_bool());
            if delta > 0.0 && muted && next > 0.0 {
                if vol.SetMute(false, std::ptr::null()).is_ok() {
                    muted = false;
                }
            }
            Some((next, muted || next <= 0.001))
        }
    }

    pub fn set_master_volume(scalar: f32) -> Option<(f32, bool)> {
        if !scalar.is_finite() {
            return None;
        }
        let _com = ComGuard::acquire();
        let vol = default_render_volume()?;
        unsafe {
            let next = scalar.clamp(0.0, 1.0);
            vol.SetMasterVolumeLevelScalar(next, std::ptr::null()).ok()?;
            let muted = if next > 0.001 {
                let _ = vol.SetMute(false, std::ptr::null());
                false
            } else {
                vol.GetMute().ok().is_some_and(|b| b.as_bool())
            };
            Some((next, muted || next <= 0.001))
        }
    }

    pub fn toggle_master_mute() -> Option<(f32, bool)> {
        let _com = ComGuard::acquire();
        let vol = default_render_volume()?;
        unsafe {
            let cur_mute = vol.GetMute().ok()?.as_bool();
            let next_mute = !cur_mute;
            vol.SetMute(next_mute, std::ptr::null()).ok()?;
            let level = vol.GetMasterVolumeLevelScalar().unwrap_or(0.0).clamp(0.0, 1.0);
            Some((level, next_mute))
        }
    }
}

#[cfg(windows)]
pub use imp::{
    current_default_audio_output, get_master_volume, is_mic_muted, list_audio_outputs,
    set_default_audio_output, set_master_volume, set_mic_mute, step_master_volume,
    toggle_master_mute,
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
pub fn set_master_volume(_scalar: f32) -> Option<(f32, bool)> {
    None
}
#[cfg(not(windows))]
pub fn toggle_master_mute() -> Option<(f32, bool)> {
    None
}
