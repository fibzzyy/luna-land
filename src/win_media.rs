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
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, SyncSender};
    use std::sync::{Arc, OnceLock};
    use std::time::Instant;
    use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
    use windows::Media::Control::{
        CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus, MediaPropertiesChangedEventArgs,
    };
    use windows::Storage::Streams::{DataReader, InputStreamOptions};
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    struct PollJob {
        include_base64: bool,
        cached_thumb_sig: Option<u64>,
        reply: Box<dyn FnOnce(MediaSnapshot) + Send>,
    }

    struct WorkerState {
        manager: Option<GlobalSystemMediaTransportControlsSessionManager>,
        manager_token: Option<EventRegistrationToken>,
        session: Option<GlobalSystemMediaTransportControlsSession>,
        props_token: Option<EventRegistrationToken>,
        session_dirty: Arc<AtomicBool>,
        props_dirty: Arc<AtomicBool>,
        cached_app: String,
        cached_title: String,
        cached_artist: String,
        cached_thumb_sig: u64,
        cached_duration: f64,
        last_position: f64,
    }

    impl WorkerState {
        fn new() -> Self {
            Self {
                manager: None,
                manager_token: None,
                session: None,
                props_token: None,
                session_dirty: Arc::new(AtomicBool::new(true)),
                props_dirty: Arc::new(AtomicBool::new(true)),
                cached_app: String::new(),
                cached_title: String::new(),
                cached_artist: String::new(),
                cached_thumb_sig: 0,
                cached_duration: -1.0,
                last_position: 0.0,
            }
        }

        fn detach_session(&mut self) {
            if let (Some(sess), Some(tok)) = (self.session.take(), self.props_token.take()) {
                let _ = sess.RemoveMediaPropertiesChanged(tok);
            }
            self.cached_app.clear();
            self.cached_title.clear();
            self.cached_artist.clear();
            self.cached_thumb_sig = 0;
            self.cached_duration = -1.0;
            self.last_position = 0.0;
            self.props_dirty.store(true, Ordering::Release);
        }

        fn detach_manager(&mut self) {
            self.detach_session();
            if let (Some(mgr), Some(tok)) = (self.manager.take(), self.manager_token.take()) {
                let _ = mgr.RemoveCurrentSessionChanged(tok);
            }
            self.session_dirty.store(true, Ordering::Release);
        }

        fn ensure_session(&mut self) -> Option<GlobalSystemMediaTransportControlsSession> {
            if self.manager.is_none() {
                let op = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().ok()?;
                let mgr = op.get().ok()?;
                let sd = self.session_dirty.clone();
                let pd = self.props_dirty.clone();
                let handler = TypedEventHandler::<
                    GlobalSystemMediaTransportControlsSessionManager,
                    CurrentSessionChangedEventArgs,
                >::new(move |_, _| {
                    sd.store(true, Ordering::Release);
                    pd.store(true, Ordering::Release);
                    Ok(())
                });
                self.manager_token = mgr.CurrentSessionChanged(&handler).ok();
                self.manager = Some(mgr);
                self.session_dirty.store(true, Ordering::Release);
            }

            if self.session_dirty.swap(false, Ordering::AcqRel) || self.session.is_none() {
                self.detach_session();
                let mgr = self.manager.as_ref()?;
                let Ok(sess) = mgr.GetCurrentSession() else {
                    return None;
                };
                let pd = self.props_dirty.clone();
                let handler = TypedEventHandler::<
                    GlobalSystemMediaTransportControlsSession,
                    MediaPropertiesChangedEventArgs,
                >::new(move |_, _| {
                    pd.store(true, Ordering::Release);
                    Ok(())
                });
                self.props_token = sess.MediaPropertiesChanged(&handler).ok();
                self.cached_app = sess
                    .SourceAppUserModelId()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                self.session = Some(sess);
                self.props_dirty.store(true, Ordering::Release);
            }

            self.session.clone()
        }

        fn query(&mut self, include_base64: bool, caller_thumb_sig: Option<u64>) -> MediaSnapshot {
            let Some(session) = self.ensure_session() else {
                return MediaSnapshot::default();
            };

            let playback_info = match session.GetPlaybackInfo() {
                Ok(p) => Some(p),
                Err(_) => {
                    self.detach_manager();
                    let Some(s2) = self.ensure_session() else {
                        return MediaSnapshot::default();
                    };
                    s2.GetPlaybackInfo().ok()
                }
            };
            let Some(session) = self.session.clone() else {
                return MediaSnapshot::default();
            };

            let playing = playback_info
                .as_ref()
                .and_then(|p| p.PlaybackStatus().ok())
                .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                .unwrap_or(false);
            let playback_rate = playback_info
                .as_ref()
                .and_then(|p| p.PlaybackRate().ok())
                .and_then(|r| r.GetDouble().ok())
                .filter(|&v| v.is_finite() && (0.25..=4.0).contains(&v))
                .unwrap_or(1.0);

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
                        if updated.UniversalTime > 125_911_584_000_000_000
                            && now_ticks > updated.UniversalTime
                        {
                            let elapsed = (now_ticks - updated.UniversalTime) as f64 / 10_000_000.0;
                            if elapsed > 0.0 && elapsed < 3600.0 {
                                position += elapsed * playback_rate;
                            }
                        }
                    }
                }
            }
            if !position.is_finite() {
                position = 0.0;
            }
            if !duration.is_finite() {
                duration = 0.0;
            }
            if duration > 0.0 {
                position = position.clamp(0.0, duration);
            }

            let duration_changed =
                self.cached_duration >= 0.0 && (duration - self.cached_duration).abs() > 1.5;
            let pos_jumped_back = position + 3.0 < self.last_position;
            self.last_position = position;
            let need_props = include_base64
                || self.props_dirty.swap(false, Ordering::AcqRel)
                || self.cached_title.is_empty()
                || duration_changed
                || pos_jumped_back
                || (self.cached_thumb_sig != 0 && caller_thumb_sig != Some(self.cached_thumb_sig));

            let mut thumbnail_raw = None;
            let mut mime = None;
            if need_props {
                if let Ok(props_op) = session.TryGetMediaPropertiesAsync() {
                    if let Ok(props) = props_op.get() {
                        let title = props.Title().map(|s| s.to_string_lossy()).unwrap_or_default();
                        let artist = props.Artist().map(|s| s.to_string_lossy()).unwrap_or_default();
                        let same_meta = !include_base64
                            && !title.is_empty()
                            && title == self.cached_title
                            && artist == self.cached_artist
                            && self.cached_thumb_sig != 0
                            && caller_thumb_sig == Some(self.cached_thumb_sig);
                        if !same_meta {
                            let mut thumb_size = 0u64;
                            if let Ok(thumb_ref) = props.Thumbnail() {
                                if let Ok(stream_op) = thumb_ref.OpenReadAsync() {
                                    if let Ok(stream) = stream_op.get() {
                                        let size = stream.Size().unwrap_or(0);
                                        thumb_size = size;
                                        let sig_now = hash_sig(&title, &artist, thumb_size);
                                        let need_bytes =
                                            include_base64 || caller_thumb_sig != Some(sig_now);
                                        if need_bytes && size > 0 && size <= 512 * 1024 {
                                            mime = stream
                                                .ContentType()
                                                .ok()
                                                .map(|s| s.to_string_lossy())
                                                .filter(|s| !s.is_empty())
                                                .or_else(|| Some("image/jpeg".to_string()));
                                            if let Ok(input) = stream.GetInputStreamAt(0) {
                                                if let Ok(reader) = DataReader::CreateDataReader(&input) {
                                                    let _ = reader.SetInputStreamOptions(
                                                        InputStreamOptions::ReadAhead,
                                                    );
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
                            self.cached_title = title;
                            self.cached_artist = artist;
                            self.cached_thumb_sig =
                                hash_sig(&self.cached_title, &self.cached_artist, thumb_size);
                        }
                    }
                }
                self.cached_duration = duration;
            }

            let thumbnail = if include_base64 {
                thumbnail_raw.as_deref().map(encode_base64)
            } else {
                None
            };

            MediaSnapshot {
                available: !self.cached_title.is_empty() || playing,
                title: self.cached_title.clone(),
                artist: self.cached_artist.clone(),
                app: self.cached_app.clone(),
                position,
                duration,
                playing,
                playback_rate,
                thumbnail,
                mime,
                thumbnail_raw,
                thumb_sig: self.cached_thumb_sig,
                sampled_at,
            }
        }
    }

    static WORKER_TX: OnceLock<SyncSender<PollJob>> = OnceLock::new();

    fn worker_tx() -> &'static SyncSender<PollJob> {
        WORKER_TX.get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<PollJob>(2);
            let _ = std::thread::Builder::new()
                .name("media".into())
                .stack_size(512 * 1024)
                .spawn(move || {
                    unsafe {
                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    }
                    let mut state = WorkerState::new();
                    while let Ok(job) = rx.recv() {
                        let snap = state.query(job.include_base64, job.cached_thumb_sig);
                        (job.reply)(snap);
                    }
                    state.detach_manager();
                });
            tx
        })
    }

    fn hash_sig(title: &str, artist: &str, size: u64) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        title.hash(&mut h);
        artist.hash(&mut h);
        size.hash(&mut h);
        h.finish()
    }

    pub fn request_media_poll<F>(cached_thumb_sig: Option<u64>, on_done: F) -> bool
    where
        F: FnOnce(MediaSnapshot) + Send + 'static,
    {
        worker_tx()
            .try_send(PollJob {
                include_base64: false,
                cached_thumb_sig,
                reply: Box::new(on_done),
            })
            .is_ok()
    }

    pub fn query_media(include_base64: bool) -> MediaSnapshot {
        let (tx, rx) = mpsc::sync_channel(1);
        let sent = worker_tx()
            .send(PollJob {
                include_base64,
                cached_thumb_sig: None,
                reply: Box::new(move |snap| {
                    let _ = tx.send(snap);
                }),
            })
            .is_ok();
        if sent {
            rx.recv().unwrap_or_default()
        } else {
            MediaSnapshot::default()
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
pub use imp::{query_media, request_media_poll};

#[cfg(not(windows))]
pub fn query_media(_include_base64: bool) -> MediaSnapshot {
    MediaSnapshot::default()
}

#[cfg(not(windows))]
pub fn request_media_poll<F>(_cached_thumb_sig: Option<u64>, on_done: F) -> bool
where
    F: FnOnce(MediaSnapshot) + Send + 'static,
{
    on_done(MediaSnapshot::default());
    true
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
    if lower.contains("brave") {
        return "Brave".into();
    }
    if lower.contains("applemusic") {
        return "Apple Music".into();
    }
    if lower.contains("vlc") {
        return "VLC".into();
    }
    raw.split(['!', '.', '\\', '/'])
        .rfind(|seg| !seg.is_empty() && !seg.eq_ignore_ascii_case("exe"))
        .unwrap_or(raw)
        .to_string()
}
