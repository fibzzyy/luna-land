use serde::Serialize;
use std::time::Instant;

#[derive(Clone, Debug, Serialize)]
pub struct MediaSnapshot {
    pub available: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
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
    #[serde(skip)]
    pub raw_position: f64,
    #[serde(skip)]
    pub last_updated_ticks: i64,
    #[serde(skip)]
    pub sampled_utc_ticks: i64,
    #[serde(skip)]
    pub has_timeline: bool,
}

impl Default for MediaSnapshot {
    fn default() -> Self {
        Self {
            available: false,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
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
            raw_position: 0.0,
            last_updated_ticks: 0,
            sampled_utc_ticks: 0,
            has_timeline: false,
        }
    }
}

/// Steady playhead clock modeled on open-source SMTC sync engines (Lyricod-App MediaClock/Playhead).
/// Prevents pause/resume time-warps when players resend a stale (Position, LastUpdatedTime) tuple,
/// ignores tiny jitter (<= 0.25s), and snaps cleanly on seeks, state transitions, or >0.25s drift.
#[derive(Clone, Debug)]
pub struct MediaClock {
    last_timeline_key: Option<(i64, i64)>,
    pub base_pos: f64,
    pub base_at: Instant,
    pub playing: bool,
    pub rate: f64,
    pub seek_hold_until: Option<Instant>,
}

impl Default for MediaClock {
    fn default() -> Self {
        Self {
            last_timeline_key: None,
            base_pos: 0.0,
            base_at: Instant::now(),
            playing: false,
            rate: 1.0,
            seek_hold_until: None,
        }
    }
}

impl MediaClock {
    pub const TOLERANCE_SEC: f64 = 0.25;

    pub fn raw_position(&self, now: Instant) -> f64 {
        if !self.playing {
            return self.base_pos.max(0.0);
        }
        let dt = now.saturating_duration_since(self.base_at).as_secs_f64();
        (self.base_pos + dt * self.rate).max(0.0)
    }

    pub fn position(&self, now: Instant, duration: f64) -> f64 {
        let p = self.raw_position(now);
        if duration.is_finite() && duration > 0.0 {
            p.clamp(0.0, duration)
        } else {
            p
        }
    }

    pub fn reset(&mut self, now: Instant) {
        self.last_timeline_key = None;
        self.base_pos = 0.0;
        self.base_at = now;
        self.playing = false;
        self.rate = 1.0;
        self.seek_hold_until = None;
    }

    /// Immediately jump the local playhead when the user scrubs the music bar.
    /// Holds against stale in-flight SMTC polls for 700ms so the bar never snaps back.
    pub fn jump_to(&mut self, sec: f64, now: Instant) {
        if sec.is_finite() {
            self.base_pos = sec.max(0.0);
            self.base_at = now;
            self.seek_hold_until = Some(now + std::time::Duration::from_millis(700));
        }
    }

    /// Apply a new SMTC snapshot. Returns `true` if the playhead was re-anchored (seek/pause/resume/drift).
    pub fn apply(&mut self, snap: &MediaSnapshot, track_changed: bool, now: Instant) -> bool {
        let safe_rate = if snap.playback_rate.is_finite() && (0.25..=4.0).contains(&snap.playback_rate) {
            snap.playback_rate
        } else {
            1.0
        };
        let timeline_key = if snap.has_timeline {
            Some(((snap.raw_position * 1000.0).round() as i64, snap.last_updated_ticks))
        } else {
            None
        };
        let prev_key = self.last_timeline_key;
        let prev_ticks = prev_key.map(|(_, t)| t).unwrap_or(0);
        let timeline_changed = timeline_key.is_some() && timeline_key != prev_key;
        // Key anti-timewarp rule:
        // 1) On track change, Spotify often fires MediaPropertiesChanged BEFORE TimelinePropertiesChanged,
        //    so timeline_key still equals the PREVIOUS song's ending position! Reset to 0.0 instead of jumping.
        // 2) On pause -> resume, players often resend stale (Position, LastUpdatedTime) or nudge position
        //    by a few ms while keeping the old pre-pause LastUpdatedTime. Never extrapolate pause duration.
        let fresh = timeline_changed;

        let cur_raw = if track_changed {
            0.0
        } else {
            self.raw_position(now)
        };
        let resuming = !self.playing && snap.playing && !track_changed;
        let ticks_advanced = snap.last_updated_ticks != prev_ticks;

        let mut reported_pos = if fresh {
            let mut p = snap.raw_position.max(0.0);
            if snap.playing
                && snap.last_updated_ticks > 125_911_584_000_000_000
                && snap.sampled_utc_ticks >= snap.last_updated_ticks
                && (ticks_advanced || track_changed)
            {
                let elapsed = (snap.sampled_utc_ticks - snap.last_updated_ticks) as f64 / 10_000_000.0;
                let stale_resume = resuming && elapsed > 2.0;
                let stale_track_start = track_changed && snap.raw_position < 0.05 && elapsed > 2.5;
                if !stale_resume && !stale_track_start && (0.0..3600.0).contains(&elapsed) {
                    p += elapsed * safe_rate;
                }
            }
            if snap.playing {
                let handoff = now.saturating_duration_since(snap.sampled_at).as_secs_f64();
                if handoff > 0.0 && handoff < 10.0 {
                    p += handoff * safe_rate;
                }
            }
            p
        } else {
            cur_raw
        };

        if !reported_pos.is_finite() {
            reported_pos = 0.0;
        }
        if snap.duration.is_finite() && snap.duration > 0.0 {
            reported_pos = reported_pos.clamp(0.0, snap.duration);
        } else {
            reported_pos = reported_pos.max(0.0);
        }

        let state_changed = track_changed
            || snap.playing != self.playing
            || (safe_rate - self.rate).abs() > 0.01;
        let drifted = fresh && (reported_pos - cur_raw).abs() > Self::TOLERANCE_SEC;
        let hold_active = self.seek_hold_until.is_some_and(|u| now < u);
        if hold_active && !track_changed && (reported_pos - cur_raw).abs() > 1.5 {
            self.playing = snap.playing;
            self.rate = safe_rate;
            return false;
        }
        self.last_timeline_key = timeline_key;
        if !hold_active || (fresh && (reported_pos - cur_raw).abs() <= 1.5) {
            self.seek_hold_until = None;
        }

        if state_changed || drifted {
            self.base_pos = reported_pos;
            self.base_at = now;
            self.playing = snap.playing;
            self.rate = safe_rate;
            true
        } else {
            false
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::MediaSnapshot;
    use std::hash::{Hash, Hasher};
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
    use std::sync::mpsc::{self, SyncSender};
    use std::sync::{Arc, OnceLock};
    use std::time::Instant;
    use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
    use windows::Media::Control::{
        CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus, MediaPropertiesChangedEventArgs,
        PlaybackInfoChangedEventArgs, SessionsChangedEventArgs, TimelinePropertiesChangedEventArgs,
    };
    use windows::Storage::Streams::{DataReader, InputStreamOptions};
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

    static WAKE_HWND: AtomicIsize = AtomicIsize::new(0);
    static WAKE_MSG: AtomicU32 = AtomicU32::new(0);

    pub fn set_media_wakeup(hwnd_raw: usize, msg: u32) {
        WAKE_HWND.store(hwnd_raw as isize, Ordering::Release);
        WAKE_MSG.store(msg, Ordering::Release);
    }

    fn notify_ui_wake() {
        let hwnd = WAKE_HWND.load(Ordering::Acquire) as HWND;
        let msg = WAKE_MSG.load(Ordering::Acquire);
        if !hwnd.is_null() && msg != 0 {
            unsafe { PostMessageW(hwnd, msg, 0, 0) };
        }
    }

    struct PollJob {
        include_base64: bool,
        cached_thumb_sig: Option<u64>,
        reply: Box<dyn FnOnce(MediaSnapshot) + Send>,
    }

    struct WorkerState {
        manager: Option<GlobalSystemMediaTransportControlsSessionManager>,
        manager_token: Option<EventRegistrationToken>,
        sessions_token: Option<EventRegistrationToken>,
        session: Option<GlobalSystemMediaTransportControlsSession>,
        props_token: Option<EventRegistrationToken>,
        timeline_token: Option<EventRegistrationToken>,
        playback_token: Option<EventRegistrationToken>,
        session_dirty: Arc<AtomicBool>,
        props_dirty: Arc<AtomicBool>,
        cached_app: String,
        cached_title: String,
        cached_artist: String,
        cached_album: String,
        cached_thumb_sig: u64,
        cached_thumb_bytes_hash: u64,
        prev_track_thumb_hash: u64,
        prev_track_album: String,
        thumb_verify_until: Option<Instant>,
        empty_thumb_retry_until: Option<Instant>,
        last_thumb_check_at: Option<Instant>,
        cached_duration: f64,
        last_position: f64,
        last_raw_pos: f64,
        last_updated_ticks: i64,
    }

    impl WorkerState {
        fn new() -> Self {
            Self {
                manager: None,
                manager_token: None,
                sessions_token: None,
                session: None,
                props_token: None,
                timeline_token: None,
                playback_token: None,
                session_dirty: Arc::new(AtomicBool::new(true)),
                props_dirty: Arc::new(AtomicBool::new(true)),
                cached_app: String::new(),
                cached_title: String::new(),
                cached_artist: String::new(),
                cached_album: String::new(),
                cached_thumb_sig: 0,
                cached_thumb_bytes_hash: 0,
                prev_track_thumb_hash: 0,
                prev_track_album: String::new(),
                thumb_verify_until: None,
                empty_thumb_retry_until: None,
                last_thumb_check_at: None,
                cached_duration: -1.0,
                last_position: 0.0,
                last_raw_pos: 0.0,
                last_updated_ticks: 0,
            }
        }

        fn detach_session(&mut self) {
            if let Some(sess) = self.session.take() {
                if let Some(tok) = self.props_token.take() {
                    let _ = sess.RemoveMediaPropertiesChanged(tok);
                }
                if let Some(tok) = self.timeline_token.take() {
                    let _ = sess.RemoveTimelinePropertiesChanged(tok);
                }
                if let Some(tok) = self.playback_token.take() {
                    let _ = sess.RemovePlaybackInfoChanged(tok);
                }
            } else {
                self.props_token = None;
                self.timeline_token = None;
                self.playback_token = None;
            }
            self.cached_app.clear();
            self.cached_title.clear();
            self.cached_artist.clear();
            self.cached_album.clear();
            self.cached_thumb_sig = 0;
            self.cached_thumb_bytes_hash = 0;
            self.prev_track_thumb_hash = 0;
            self.prev_track_album.clear();
            self.thumb_verify_until = None;
            self.empty_thumb_retry_until = None;
            self.last_thumb_check_at = None;
            self.cached_duration = -1.0;
            self.last_position = 0.0;
            self.last_raw_pos = 0.0;
            self.last_updated_ticks = 0;
            self.props_dirty.store(true, Ordering::Release);
        }

        fn detach_manager(&mut self) {
            self.detach_session();
            if let Some(mgr) = self.manager.take() {
                if let Some(tok) = self.manager_token.take() {
                    let _ = mgr.RemoveCurrentSessionChanged(tok);
                }
                if let Some(tok) = self.sessions_token.take() {
                    let _ = mgr.RemoveSessionsChanged(tok);
                }
            } else {
                self.manager_token = None;
                self.sessions_token = None;
            }
            self.session_dirty.store(true, Ordering::Release);
        }

        fn choose_best_session(
            mgr: &GlobalSystemMediaTransportControlsSessionManager,
        ) -> Option<GlobalSystemMediaTransportControlsSession> {
            let current = mgr.GetCurrentSession().ok();
            let current_app = current
                .as_ref()
                .and_then(|s| s.SourceAppUserModelId().ok())
                .map(|s| s.to_string_lossy());

            let score_session = |s: &GlobalSystemMediaTransportControlsSession| -> u8 {
                let playing = s
                    .GetPlaybackInfo()
                    .ok()
                    .and_then(|p| p.PlaybackStatus().ok())
                    .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                    .unwrap_or(false);
                let has_tl = s
                    .GetTimelineProperties()
                    .ok()
                    .and_then(|t| Some(t.EndTime().ok()?.Duration > t.StartTime().ok()?.Duration))
                    .unwrap_or(false);
                let is_exact_cur = current.as_ref() == Some(s);
                let is_same_app = current_app
                    .as_deref()
                    .zip(s.SourceAppUserModelId().ok().map(|v| v.to_string_lossy()).as_deref())
                    .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
                let mut sc = 0u8;
                if playing {
                    sc += 16;
                }
                if is_exact_cur {
                    sc += 5;
                } else if is_same_app {
                    sc += 1;
                }
                if has_tl {
                    sc += 2;
                }
                sc
            };

            let mut best: Option<(u8, GlobalSystemMediaTransportControlsSession)> = None;
            if let Ok(list) = mgr.GetSessions() {
                let n = list.Size().unwrap_or(0);
                for i in 0..n {
                    if let Ok(s) = list.GetAt(i) {
                        let sc = score_session(&s);
                        if best.as_ref().is_none_or(|(bs, _)| sc > *bs) {
                            best = Some((sc, s));
                        }
                    }
                }
            }
            best.map(|(_, s)| s).or(current)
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
                    notify_ui_wake();
                    Ok(())
                });
                self.manager_token = mgr.CurrentSessionChanged(&handler).ok();

                let sd2 = self.session_dirty.clone();
                let sh = TypedEventHandler::<
                    GlobalSystemMediaTransportControlsSessionManager,
                    SessionsChangedEventArgs,
                >::new(move |_, _| {
                    sd2.store(true, Ordering::Release);
                    notify_ui_wake();
                    Ok(())
                });
                self.sessions_token = mgr.SessionsChanged(&sh).ok();

                self.manager = Some(mgr);
                self.session_dirty.store(true, Ordering::Release);
            }

            if self.session_dirty.swap(false, Ordering::AcqRel) || self.session.is_none() {
                let mgr = self.manager.as_ref()?;
                let Some(chosen) = Self::choose_best_session(mgr) else {
                    self.detach_session();
                    return None;
                };
                let chosen_app = chosen
                    .SourceAppUserModelId()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let same_sess = self.session.as_ref() == Some(&chosen);
                if !same_sess {
                    self.detach_session();
                    let pd = self.props_dirty.clone();
                    let handler = TypedEventHandler::<
                        GlobalSystemMediaTransportControlsSession,
                        MediaPropertiesChangedEventArgs,
                    >::new(move |_, _| {
                        pd.store(true, Ordering::Release);
                        notify_ui_wake();
                        Ok(())
                    });
                    self.props_token = chosen.MediaPropertiesChanged(&handler).ok();

                    let tl_handler = TypedEventHandler::<
                        GlobalSystemMediaTransportControlsSession,
                        TimelinePropertiesChangedEventArgs,
                    >::new(move |_, _| {
                        notify_ui_wake();
                        Ok(())
                    });
                    self.timeline_token = chosen.TimelinePropertiesChanged(&tl_handler).ok();

                    let sd_pb = self.session_dirty.clone();
                    let pb_handler = TypedEventHandler::<
                        GlobalSystemMediaTransportControlsSession,
                        PlaybackInfoChangedEventArgs,
                    >::new(move |_, _| {
                        sd_pb.store(true, Ordering::Release);
                        notify_ui_wake();
                        Ok(())
                    });
                    self.playback_token = chosen.PlaybackInfoChanged(&pb_handler).ok();

                    self.cached_app = chosen_app;
                    self.session = Some(chosen);
                    self.props_dirty.store(true, Ordering::Release);
                }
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

            let mut playing = playback_info
                .as_ref()
                .and_then(|p| p.PlaybackStatus().ok())
                .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                .unwrap_or(false);

            // Multi-browser / multi-player fix: if the currently attached session is NOT playing,
            // check if another registered SMTC session (e.g. a newly playing browser tab) is actively
            // Playing even when Windows didn't fire CurrentSessionChanged / SessionsChanged.
            let mut session = session;
            let mut playback_info = playback_info;
            if !playing {
                if let Some(mgr) = self.manager.as_ref() {
                    if let Some(better) = Self::choose_best_session(mgr) {
                        let better_playing = better
                            .GetPlaybackInfo()
                            .ok()
                            .and_then(|p| p.PlaybackStatus().ok())
                            .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                            .unwrap_or(false);
                        if better_playing && self.session.as_ref() != Some(&better) {
                            self.session_dirty.store(true, Ordering::Release);
                            if let Some(switched) = self.ensure_session() {
                                playback_info = switched.GetPlaybackInfo().ok();
                                playing = playback_info
                                    .as_ref()
                                    .and_then(|p| p.PlaybackStatus().ok())
                                    .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                                    .unwrap_or(false);
                                session = switched;
                            }
                        }
                    }
                }
            }
            let playback_rate = playback_info
                .as_ref()
                .and_then(|p| p.PlaybackRate().ok())
                .and_then(|r| r.GetDouble().ok())
                .filter(|&v| v.is_finite() && (0.25..=4.0).contains(&v))
                .unwrap_or(1.0);

            let mut position = 0.0f64;
            let mut raw_position = 0.0f64;
            let mut duration = 0.0f64;
            let mut last_updated_ticks = 0i64;
            let sampled_at = Instant::now();
            let sampled_utc_ticks = win_utc_ticks();
            if let Ok(timeline) = session.GetTimelineProperties() {
                let start_sec = timeline
                    .StartTime()
                    .map(|s| (s.Duration as f64) / 10_000_000.0)
                    .unwrap_or(0.0)
                    .max(0.0);
                if let Ok(pos) = timeline.Position() {
                    raw_position = ((pos.Duration as f64) / 10_000_000.0 - start_sec).max(0.0);
                    position = raw_position;
                }
                if let Ok(end) = timeline.EndTime() {
                    duration = ((end.Duration as f64) / 10_000_000.0 - start_sec).max(0.0);
                }
                if let Ok(updated) = timeline.LastUpdatedTime() {
                    last_updated_ticks = updated.UniversalTime;
                    if playing
                        && updated.UniversalTime > 125_911_584_000_000_000
                        && sampled_utc_ticks > updated.UniversalTime
                    {
                        let elapsed = (sampled_utc_ticks - updated.UniversalTime) as f64 / 10_000_000.0;
                        let suspicious_stale_zero = raw_position < 0.05
                            && elapsed > 12.0
                            && self.props_dirty.load(Ordering::Acquire);
                        if !suspicious_stale_zero && elapsed > 0.0 && elapsed < 3600.0 {
                            position += elapsed * playback_rate;
                        }
                    }
                    self.last_updated_ticks = updated.UniversalTime;
                }
                self.last_raw_pos = raw_position;
            }
            let has_timeline = duration.is_finite() && duration > 0.0;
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
            let now_q = Instant::now();
            let verifying_thumb = self.thumb_verify_until.is_some_and(|until| now_q < until);
            let verify_expired = self.thumb_verify_until.is_some_and(|until| now_q >= until);
            let empty_retrying = self.cached_thumb_bytes_hash == 0
                && self.empty_thumb_retry_until.is_some_and(|until| now_q < until);
            let due_thumb_recheck = verify_expired
                || (verifying_thumb
                    && self
                        .last_thumb_check_at
                        .is_none_or(|last| now_q.saturating_duration_since(last) >= std::time::Duration::from_millis(350)))
                || (empty_retrying
                    && self
                        .last_thumb_check_at
                        .is_none_or(|last| now_q.saturating_duration_since(last) >= std::time::Duration::from_millis(2500)));
            let need_props = include_base64
                || self.props_dirty.swap(false, Ordering::AcqRel)
                || self.cached_title.is_empty()
                || duration_changed
                || pos_jumped_back
                || due_thumb_recheck
                || (self.cached_thumb_sig != 0 && caller_thumb_sig != Some(self.cached_thumb_sig));

            let mut thumbnail_raw = None;
            let mut mime = None;
            if need_props {
                if let Ok(props_op) = session.TryGetMediaPropertiesAsync() {
                    if let Ok(props) = props_op.get() {
                        let title = props.Title().map(|s| s.to_string_lossy()).unwrap_or_default();
                        let artist = props.Artist().map(|s| s.to_string_lossy()).unwrap_or_default();
                        let album = props.AlbumTitle().map(|s| s.to_string_lossy()).unwrap_or_default();
                        let track_meta_changed = !self.cached_title.is_empty()
                            && (title != self.cached_title
                                || artist != self.cached_artist
                                || album != self.cached_album);
                        if track_meta_changed {
                            // Remember previous track's actual cover bytes hash so Apple Music
                            // returning a stale previous-track Thumbnail() right after track
                            // change is rejected instead of locked onto the new song.
                            if self.cached_thumb_bytes_hash != 0 {
                                self.prev_track_thumb_hash = self.cached_thumb_bytes_hash;
                                self.prev_track_album = self.cached_album.clone();
                            }
                            self.cached_thumb_bytes_hash = 0;
                            self.cached_thumb_sig = 0;
                            self.thumb_verify_until = Some(now_q + std::time::Duration::from_secs(6));
                            self.empty_thumb_retry_until = Some(now_q + std::time::Duration::from_secs(30));
                            self.last_thumb_check_at = None;
                        }
                        if self.empty_thumb_retry_until.is_some_and(|until| now_q >= until) {
                            self.empty_thumb_retry_until = None;
                        }
                        let verifying_now = self.thumb_verify_until.is_some_and(|until| now_q < until);
                        let same_meta = !include_base64
                            && !track_meta_changed
                            && !verifying_now
                            && !title.is_empty()
                            && title == self.cached_title
                            && artist == self.cached_artist
                            && album == self.cached_album
                            && self.cached_thumb_sig != 0
                            && caller_thumb_sig == Some(self.cached_thumb_sig);
                        if !same_meta {
                            self.last_thumb_check_at = Some(now_q);
                            let mut read_bytes: Option<Vec<u8>> = None;
                            if let Ok(thumb_ref) = props.Thumbnail() {
                                if let Ok(stream_op) = thumb_ref.OpenReadAsync() {
                                    if let Ok(stream) = stream_op.get() {
                                        let size = stream.Size().unwrap_or(0);
                                        if size > 0 && size <= super::MAX_THUMB_BYTES {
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
                                                    let mut buf = Vec::with_capacity(size as usize);
                                                    let mut remaining = size as u32;
                                                    while remaining > 0 {
                                                        let Ok(load_op) = reader.LoadAsync(remaining) else {
                                                            break;
                                                        };
                                                        let Ok(loaded) = load_op.get() else {
                                                            break;
                                                        };
                                                        if loaded == 0 {
                                                            break;
                                                        }
                                                        let mut chunk = vec![0u8; loaded as usize];
                                                        if reader.ReadBytes(&mut chunk).is_err() {
                                                            buf.clear();
                                                            break;
                                                        }
                                                        buf.extend_from_slice(&chunk);
                                                        remaining = remaining.saturating_sub(loaded);
                                                    }
                                                    let _ = reader.Close();
                                                    if buf.len() == size as usize {
                                                        read_bytes = Some(buf);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            let bytes_hash = read_bytes.as_deref().map(super::hash_thumb_bytes).unwrap_or(0);
                            let allow_stale_fallback = !verifying_now;
                            let decision = super::decide_track_thumbnail(
                                bytes_hash,
                                self.prev_track_thumb_hash,
                                &album,
                                &self.prev_track_album,
                                self.cached_thumb_bytes_hash,
                                allow_stale_fallback,
                            );
                            match decision {
                                super::ThumbDecision::AcceptNew => {
                                    let sig_now = hash_sig(&title, &artist, bytes_hash);
                                    if include_base64 || caller_thumb_sig != Some(sig_now) {
                                        thumbnail_raw = read_bytes;
                                    }
                                    self.cached_thumb_bytes_hash = bytes_hash;
                                    self.cached_thumb_sig = sig_now;
                                    self.empty_thumb_retry_until = None;
                                    let same_album = !album.trim().is_empty()
                                        && !self.prev_track_album.trim().is_empty()
                                        && album.trim().eq_ignore_ascii_case(self.prev_track_album.trim());
                                    // If we got a genuinely fresh cover different from previous track,
                                    // shorten verification window; if same album matched cleanly, stop re-reading.
                                    if bytes_hash != 0
                                        && bytes_hash != self.prev_track_thumb_hash
                                        && verifying_now
                                    {
                                        self.thumb_verify_until = Some(now_q + std::time::Duration::from_secs(2));
                                    } else if allow_stale_fallback || same_album {
                                        self.thumb_verify_until = None;
                                    }
                                }
                                super::ThumbDecision::KeepUnchanged => {
                                    let sig_now = hash_sig(&title, &artist, bytes_hash);
                                    if include_base64 || caller_thumb_sig != Some(sig_now) {
                                        thumbnail_raw = read_bytes;
                                    }
                                    self.cached_thumb_sig = sig_now;
                                    self.empty_thumb_retry_until = None;
                                    if allow_stale_fallback {
                                        self.thumb_verify_until = None;
                                    }
                                }
                                super::ThumbDecision::RejectStaleWait => {
                                    // Leave thumbnail empty until player finishes updating cover bytes
                                    thumbnail_raw = None;
                                    mime = None;
                                    self.cached_thumb_sig = 0;
                                    self.cached_thumb_bytes_hash = 0;
                                    if allow_stale_fallback {
                                        self.thumb_verify_until = None;
                                    }
                                    if bytes_hash == 0 && self.empty_thumb_retry_until.is_none() {
                                        self.empty_thumb_retry_until =
                                            Some(now_q + std::time::Duration::from_secs(30));
                                    }
                                }
                            }
                            self.cached_title = title;
                            self.cached_artist = artist;
                            self.cached_album = album;
                        } else if verify_expired {
                            self.thumb_verify_until = None;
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
                album: self.cached_album.clone(),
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
                raw_position,
                last_updated_ticks,
                sampled_utc_ticks,
                has_timeline,
            }
        }
    }

    enum WorkerMsg {
        Poll(PollJob),
        Seek(f64),
    }

    static WORKER_TX: OnceLock<SyncSender<WorkerMsg>> = OnceLock::new();

    fn worker_tx() -> &'static SyncSender<WorkerMsg> {
        WORKER_TX.get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<WorkerMsg>(4);
            let _ = std::thread::Builder::new()
                .name("media".into())
                .stack_size(512 * 1024)
                .spawn(move || {
                    unsafe {
                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    }
                    let mut state = WorkerState::new();
                    while let Ok(msg) = rx.recv() {
                        match msg {
                            WorkerMsg::Poll(job) => {
                                let snap = state.query(job.include_base64, job.cached_thumb_sig);
                                (job.reply)(snap);
                            }
                            WorkerMsg::Seek(sec) => {
                                if state.session.is_none() || state.session_dirty.load(Ordering::Acquire) {
                                    let _ = state.query(false, None);
                                }
                                if let Some(ref sess) = state.session {
                                    let start_ticks = sess
                                        .GetTimelineProperties()
                                        .ok()
                                        .and_then(|tl| tl.StartTime().ok())
                                        .map(|t| t.Duration)
                                        .unwrap_or(0);
                                    let rel_ticks = (sec.max(0.0) * 10_000_000.0).round() as i64;
                                    let target_ticks = start_ticks.saturating_add(rel_ticks);
                                    if let Ok(op) = sess.TryChangePlaybackPositionAsync(target_ticks) {
                                        let _ = op.get();
                                    }
                                    notify_ui_wake();
                                }
                            }
                        }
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

    pub fn seek_media(position_sec: f64) {
        if position_sec.is_finite() && position_sec >= 0.0 {
            let _ = worker_tx().try_send(WorkerMsg::Seek(position_sec));
        }
    }

    pub fn request_media_poll<F>(cached_thumb_sig: Option<u64>, on_done: F) -> bool
    where
        F: FnOnce(MediaSnapshot) + Send + 'static,
    {
        worker_tx()
            .try_send(WorkerMsg::Poll(PollJob {
                include_base64: false,
                cached_thumb_sig,
                reply: Box::new(on_done),
            }))
            .is_ok()
    }

    pub fn query_media(include_base64: bool) -> MediaSnapshot {
        let (tx, rx) = mpsc::sync_channel(1);
        let sent = worker_tx()
            .send(WorkerMsg::Poll(PollJob {
                include_base64,
                cached_thumb_sig: None,
                reply: Box::new(move |snap| {
                    let _ = tx.send(snap);
                }),
            }))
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

pub(crate) const MAX_THUMB_BYTES: u64 = 2 * 1024 * 1024;

pub(crate) fn hash_thumb_bytes(bytes: &[u8]) -> u64 {
    if bytes.is_empty() {
        return 0;
    }
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    if h == 0 { 1 } else { h }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ThumbDecision {
    AcceptNew,
    KeepUnchanged,
    RejectStaleWait,
}

/// Decides whether a thumbnail read right after a track change is fresh or stale
/// previous-track artwork (common on Apple Music for Windows SMTC).
pub(crate) fn decide_track_thumbnail(
    bytes_hash: u64,
    prev_track_thumb_hash: u64,
    album: &str,
    prev_album: &str,
    cached_thumb_bytes_hash: u64,
    allow_stale_fallback: bool,
) -> ThumbDecision {
    if bytes_hash == 0 {
        return ThumbDecision::RejectStaleWait;
    }
    let same_album = !album.trim().is_empty()
        && !prev_album.trim().is_empty()
        && album.trim().eq_ignore_ascii_case(prev_album.trim());
    if prev_track_thumb_hash != 0
        && bytes_hash == prev_track_thumb_hash
        && !same_album
        && !allow_stale_fallback
    {
        return ThumbDecision::RejectStaleWait;
    }
    if cached_thumb_bytes_hash != 0 && bytes_hash == cached_thumb_bytes_hash {
        ThumbDecision::KeepUnchanged
    } else {
        ThumbDecision::AcceptNew
    }
}

#[cfg(windows)]
pub use imp::{query_media, request_media_poll, seek_media, set_media_wakeup};

#[cfg(not(windows))]
pub fn seek_media(_position_sec: f64) {}

#[cfg(not(windows))]
pub fn set_media_wakeup(_hwnd_raw: usize, _msg: u32) {}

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn snap_at(raw_pos: f64, upd_ticks: i64, now_ticks: i64, playing: bool, sampled_at: Instant) -> MediaSnapshot {
        MediaSnapshot {
            available: true,
            title: "Nights".into(),
            artist: "Frank Ocean".into(),
            album: "Blonde".into(),
            app: "Spotify.exe".into(),
            position: raw_pos,
            duration: 307.0,
            playing,
            playback_rate: 1.0,
            raw_position: raw_pos,
            last_updated_ticks: upd_ticks,
            sampled_utc_ticks: now_ticks,
            has_timeline: true,
            sampled_at,
            ..Default::default()
        }
    }

    #[test]
    fn media_clock_prevents_pause_resume_timewarp() {
        let t0 = Instant::now();
        let base_ticks: i64 = 134_400_000_000_000_000;
        let mut clock = MediaClock::default();

        // 1. Track starts playing at 60.0s (fresh timeline)
        let s1 = snap_at(60.0, base_ticks, base_ticks, true, t0);
        assert!(clock.apply(&s1, true, t0));
        assert!((clock.position(t0, 307.0) - 60.0).abs() < 0.01);

        // 2. User pauses at t0 + 2s -> local clock freezes at 62.0s
        let t_pause = t0 + Duration::from_secs(2);
        let pause_ticks = base_ticks + 20_000_000;
        let s_pause = snap_at(62.0, pause_ticks, pause_ticks, false, t_pause);
        assert!(clock.apply(&s_pause, false, t_pause));
        assert!((clock.position(t_pause + Duration::from_secs(15), 307.0) - 62.0).abs() < 0.01);

        // 3. User resumes 15 seconds later, BUT Spotify resends the OLD stale (62.0s, pause_ticks)!
        let t_resume = t_pause + Duration::from_secs(15);
        let resume_ticks = pause_ticks + 150_000_000;
        let s_resume_stale = snap_at(62.0, pause_ticks, resume_ticks, true, t_resume);
        assert!(clock.apply(&s_resume_stale, false, t_resume));
        // MUST be ~62.0s, NOT 77.0s (the old bug counted the 15s pause as playback!)
        let pos_after_resume = clock.position(t_resume, 307.0);
        assert!(
            (pos_after_resume - 62.0).abs() < 0.05,
            "pause/resume timewarp detected! got {pos_after_resume:.2}s instead of 62.0s"
        );
    }

    #[test]
    fn media_clock_ignores_small_jitter_and_snaps_on_seek() {
        let t0 = Instant::now();
        let base_ticks: i64 = 134_400_000_000_000_000;
        let mut clock = MediaClock::default();

        let s1 = snap_at(30.0, base_ticks, base_ticks, true, t0);
        assert!(clock.apply(&s1, true, t0));

        // Fresh report 2s later with tiny 0.12s jitter (<= 0.25s) -> ignored smoothly
        let t1 = t0 + Duration::from_secs(2);
        let ticks1 = base_ticks + 20_000_000;
        let s_jitter = snap_at(32.12, ticks1, ticks1, true, t1);
        assert!(!clock.apply(&s_jitter, false, t1));

        // User seeks forward to 120.0s -> snaps immediately!
        let t2 = t1 + Duration::from_secs(1);
        let ticks2 = ticks1 + 10_000_000;
        let s_seek = snap_at(120.0, ticks2, ticks2, true, t2);
        assert!(clock.apply(&s_seek, false, t2));
        assert!((clock.position(t2, 307.0) - 120.0).abs() < 0.01);
    }

    #[test]
    fn media_clock_resets_to_zero_when_track_changes_with_stale_previous_timeline() {
        let t0 = Instant::now();
        let base_ticks: i64 = 134_400_000_000_000_000;
        let mut clock = MediaClock::default();

        // Song A finishes at 228.0s
        let song_a = snap_at(228.0, base_ticks, base_ticks, true, t0);
        assert!(clock.apply(&song_a, true, t0));
        assert!((clock.position(t0, 230.0) - 228.0).abs() < 0.01);

        // Song B triggers MediaPropertiesChanged BEFORE TimelinePropertiesChanged,
        // so SMTC still carries Song A's identical (228.0s, base_ticks)!
        let t1 = t0 + Duration::from_secs(2);
        let ticks1 = base_ticks + 20_000_000;
        let mut song_b_stale = snap_at(228.0, base_ticks, ticks1, true, t1);
        song_b_stale.title = "What If I Call".into();
        song_b_stale.duration = 230.0;
        assert!(clock.apply(&song_b_stale, true, t1));
        assert!(
            clock.position(t1, 160.0) < 0.1,
            "Song B must reset to 0.0s instead of keeping Song A's 228.0s!"
        );

        // 400ms later Spotify sends Song B's true timeline (0.4s, fresh ticks)
        let t2 = t1 + Duration::from_millis(400);
        let ticks2 = ticks1 + 4_000_000;
        let mut song_b_fresh = snap_at(0.4, ticks2, ticks2, true, t2);
        song_b_fresh.title = "What If I Call".into();
        song_b_fresh.duration = 160.0;
        clock.apply(&song_b_fresh, false, t2);
        assert!((clock.position(t2, 160.0) - 0.4).abs() < 0.15);
    }

    #[test]
    fn media_clock_does_not_extrapolate_stale_pause_ticks_on_resume() {
        let t0 = Instant::now();
        let base_ticks: i64 = 134_400_000_000_000_000;
        let mut clock = MediaClock::default();

        let s_play = snap_at(40.0, base_ticks, base_ticks, true, t0);
        clock.apply(&s_play, true, t0);

        let t_pause = t0 + Duration::from_secs(2);
        let pause_ticks = base_ticks + 20_000_000;
        let s_pause = snap_at(42.0, pause_ticks, pause_ticks, false, t_pause);
        clock.apply(&s_pause, false, t_pause);

        // 15s later user resumes, and Spotify nudges raw_pos by 20ms (42.02s) while keeping stale pause_ticks!
        let t_res = t_pause + Duration::from_secs(15);
        let res_ticks = pause_ticks + 150_000_000;
        let s_res = snap_at(42.02, pause_ticks, res_ticks, true, t_res);
        clock.apply(&s_res, false, t_res);
        let pos = clock.position(t_res, 307.0);
        assert!(
            (pos - 42.02).abs() < 0.1,
            "resuming with stale pause ticks must not jump forward by 15s, got {pos:.2}s"
        );
    }

    #[test]
    fn apple_music_stale_previous_cover_rejected_until_fresh_bytes_arrive() {
        let h_perunggu = hash_thumb_bytes(b"perunggu-memorandum-cover");
        let h_raim = hash_thumb_bytes(b"raim-laode-iqro-cover");
        assert_ne!(h_perunggu, h_raim);

        // 1. Track switched Perunggu ("Memorandum") -> Raim Laode ("iqro'"),
        //    but Apple Music SMTC still returns Perunggu's cover bytes!
        assert_eq!(
            decide_track_thumbnail(h_perunggu, h_perunggu, "iqro'", "Memorandum", 0, false),
            ThumbDecision::RejectStaleWait
        );
        // 2. 400ms later Apple Music delivers Raim Laode's real cover bytes.
        assert_eq!(
            decide_track_thumbnail(h_raim, h_perunggu, "iqro'", "Memorandum", 0, false),
            ThumbDecision::AcceptNew
        );
        // 3. Subsequent poll with same Raim Laode bytes keeps cover unchanged.
        assert_eq!(
            decide_track_thumbnail(h_raim, h_perunggu, "iqro'", "Memorandum", h_raim, false),
            ThumbDecision::KeepUnchanged
        );
        // 4. Two consecutive tracks from the SAME album keep artwork immediately.
        assert_eq!(
            decide_track_thumbnail(h_perunggu, h_perunggu, "Memorandum", "Memorandum", 0, false),
            ThumbDecision::AcceptNew
        );
        // 5. After timeout fallback expires, accept cover even if bytes match (compilation/single).
        assert_eq!(
            decide_track_thumbnail(h_perunggu, h_perunggu, "iqro'", "Memorandum", 0, true),
            ThumbDecision::AcceptNew
        );
        // 6. Empty stream never commits cover.
        assert_eq!(hash_thumb_bytes(&[]), 0);
        assert_eq!(
            decide_track_thumbnail(0, h_perunggu, "iqro'", "Memorandum", 0, true),
            ThumbDecision::RejectStaleWait
        );
    }

    #[test]
    fn thumb_bytes_limit_supports_high_res_covers() {
        assert!(MAX_THUMB_BYTES >= 2 * 1024 * 1024);
    }
}
