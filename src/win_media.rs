use serde::Serialize;
use std::time::Instant;

#[derive(Clone, Debug, Serialize)]
pub struct MediaSnapshot {
    pub available: bool,
    pub title: String,
    pub artist: String,
    pub app: String,
    pub position: f64,
    pub duration: f64,
    pub playing: bool,
    pub playback_rate: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(skip)]
    pub thumbnail_raw: Option<Vec<u8>>,
    #[serde(skip)]
    pub thumb_sig: u64,
    #[serde(skip)]
    pub sampled_at: Instant,
}

impl Default for MediaSnapshot {
    fn default() -> Self {
        Self {
            available: false,
            title: String::new(),
            artist: String::new(),
            app: String::new(),
            position: 0.0,
            duration: 0.0,
            playing: false,
            playback_rate: 1.0,
            thumbnail: None,
            mime: None,
            thumbnail_raw: None,
            thumb_sig: 0,
            sampled_at: Instant::now(),
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::MediaSnapshot;
    use std::hash::{Hash, Hasher};
    use std::time::Instant;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Storage::Streams::{DataReader, InputStreamOptions};

    fn hash_sig(title: &str, artist: &str, size: u64) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        title.hash(&mut h);
        artist.hash(&mut h);
        size.hash(&mut h);
        h.finish()
    }

    pub fn query_media(include_base64: bool) -> MediaSnapshot {
        query_media_cached(include_base64, None)
    }

    pub fn query_media_cached(include_base64: bool, cached_thumb_sig: Option<u64>) -> MediaSnapshot {
        let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() else {
            return MediaSnapshot::default();
        };
        let Ok(manager) = op.get() else {
            return MediaSnapshot::default();
        };
        let Ok(session) = manager.GetCurrentSession() else {
            return MediaSnapshot::default();
        };
        let Ok(props_op) = session.TryGetMediaPropertiesAsync() else {
            return MediaSnapshot::default();
        };
        let Ok(props) = props_op.get() else {
            return MediaSnapshot::default();
        };
        let title = props.Title().map(|s| s.to_string_lossy()).unwrap_or_default();
        let artist = props.Artist().map(|s| s.to_string_lossy()).unwrap_or_default();
        let app = session
            .SourceAppUserModelId()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();

        let playback_info = session.GetPlaybackInfo().ok();
        let playing = playback_info
            .as_ref()
            .and_then(|p| p.PlaybackStatus().ok())
            .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
            .unwrap_or(false);
        let playback_rate = playback_info
            .as_ref()
            .and_then(|p| p.PlaybackRate().ok())
            .and_then(|r| r.GetDouble().ok())
            .filter(|&v| v.is_finite() && v >= 0.25 && v <= 4.0)
            .unwrap_or(1.0);

        let mut thumbnail_raw = None;
        let mut mime = None;
        let mut thumb_size = 0u64;
        if let Ok(thumb_ref) = props.Thumbnail() {
            if let Ok(stream_op) = thumb_ref.OpenReadAsync() {
                if let Ok(stream) = stream_op.get() {
                    let size = stream.Size().unwrap_or(0);
                    thumb_size = size;
                    let sig_now = hash_sig(&title, &artist, thumb_size);
                    let need_bytes = include_base64 || cached_thumb_sig != Some(sig_now);
                    if need_bytes && size > 0 && size <= 512 * 1024 {
                        mime = stream
                            .ContentType()
                            .ok()
                            .map(|s| s.to_string_lossy())
                            .filter(|s| !s.is_empty())
                            .or_else(|| Some("image/jpeg".to_string()));
                        if let Ok(input) = stream.GetInputStreamAt(0) {
                            if let Ok(reader) = DataReader::CreateDataReader(&input) {
                                let _ = reader.SetInputStreamOptions(InputStreamOptions::ReadAhead);
                                if let Ok(load_op) = reader.LoadAsync(size as u32) {
                                    if let Ok(loaded) = load_op.get() {
                                        let mut buf = vec![0u8; loaded as usize];
                                        if reader.ReadBytes(&mut buf).is_ok() {
                                            thumbnail_raw = Some(buf);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let mut position = 0.0f64;
        let mut duration = 0.0f64;
        let sampled_at = Instant::now();
        if let Ok(timeline) = session.GetTimelineProperties() {
            let start_sec = timeline
                .StartTime()
                .map(|s| (s.Duration as f64) / 10_000_000.0)
                .unwrap_or(0.0)
                .max(0.0);
            if let Ok(pos) = timeline.Position() {
                position = ((pos.Duration as f64) / 10_000_000.0 - start_sec).max(0.0);
            }
            if let Ok(end) = timeline.EndTime() {
                duration = ((end.Duration as f64) / 10_000_000.0 - start_sec).max(0.0);
            }
            if playing {
                if let Ok(updated) = timeline.LastUpdatedTime() {
                    let now_ticks = win_utc_ticks();
                    if updated.UniversalTime > 125_911_584_000_000_000 && now_ticks > updated.UniversalTime {
                        let elapsed = (now_ticks - updated.UniversalTime) as f64 / 10_000_000.0;
                        if elapsed > 0.0 && elapsed < 3600.0 {
                            position += elapsed * playback_rate;
                        }
                    }
                }
            }
        }
        if duration > 0.0 {
            position = position.clamp(0.0, duration);
        }

        let thumbnail = if include_base64 {
            thumbnail_raw.as_deref().map(encode_base64)
        } else {
            None
        };
        let thumb_sig = hash_sig(&title, &artist, thumb_size);

        MediaSnapshot {
            available: !title.is_empty() || playing,
            title,
            artist,
            app,
            position,
            duration,
            playing,
            playback_rate,
            thumbnail,
            mime,
            thumbnail_raw,
            thumb_sig,
            sampled_at,
        }
    }

    fn win_utc_ticks() -> i64 {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
        let mut ft = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        unsafe { GetSystemTimeAsFileTime(&mut ft) };
        ((ft.dwHighDateTime as i64) << 32) | (ft.dwLowDateTime as i64)
    }

    fn encode_base64(input: &[u8]) -> String {
        const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
        for chunk in input.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
            let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
            let triple = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
            out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[((triple >> 6) & 0x3F) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(triple & 0x3F) as usize] as char
            } else {
                '='
            });
        }
        out
    }
}

#[cfg(windows)]
pub use imp::{query_media, query_media_cached};

#[cfg(not(windows))]
pub fn query_media(_include_base64: bool) -> MediaSnapshot {
    MediaSnapshot::default()
}

#[cfg(not(windows))]
pub fn query_media_cached(_include_base64: bool, _cached_thumb_sig: Option<u64>) -> MediaSnapshot {
    MediaSnapshot::default()
}

pub fn clean_app_name(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let lower = raw.to_ascii_lowercase();
    if lower.contains("spotify") {
        return "Spotify".into();
    }
    if lower.contains("chrome") {
        return "Chrome".into();
    }
    if lower.contains("msedge") || lower.contains("edge") {
        return "Edge".into();
    }
    if lower.contains("firefox") {
        return "Firefox".into();
    }
    if lower.contains("applemusic") || lower.contains("apple.music") {
        return "Apple Music".into();
    }
    let after_bang = raw.rsplit('!').next().unwrap_or(raw);
    after_bang
        .rsplit('.')
        .next()
        .unwrap_or(after_bang)
        .trim_end_matches(".exe")
        .to_string()
}
