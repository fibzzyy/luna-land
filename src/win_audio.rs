#[cfg(windows)]
mod imp {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{
        DEVICE_STATE_ACTIVE, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eConsole, eRender,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };

    fn ensure_com() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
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
pub use imp::{get_master_volume, is_mic_muted, set_mic_mute, step_master_volume, toggle_master_mute};

#[cfg(not(windows))]
pub fn set_mic_mute(_mute: bool) -> Result<bool, String> {
    Err("Audio control unavailable".into())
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
