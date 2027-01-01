use std::collections::HashMap;
use tiny_skia::{
    FillRule, IntSize, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

use crate::state::{LyricLine, UiConfig, format_bytes, format_idle_clock_label};
use crate::updater::{APP_VERSION, LyricCandidate, UpdateCheckResult};
use crate::win_audio::AudioOutputDevice;
use crate::win_media::{MediaSnapshot, clean_app_name};
use crate::win_system::{MemoryMetrics, PrivacyUsage, SystemStats};

static INTER_REG: &[u8] = include_bytes!("assets/Inter-Regular.ttf");
static INTER_MED: &[u8] = include_bytes!("assets/Inter-Medium.ttf");
static INTER_SEMI: &[u8] = include_bytes!("assets/Inter-SemiBold.ttf");
static INTER_BOLD: &[u8] = include_bytes!("assets/Inter-Bold.ttf");
static LUNARE_MARK_PNG: &[u8] = include_bytes!("assets/lunare-mark-white.png");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasMode {
    Compact,
    LyricsStrip,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileIconKind {
    Pdf,
    MergePdf,
    Word,
    Sheet,
    Slide,
    Image,
    ImagePng,
    ImageWebp,
    Audio,
    Video,
    Archive,
    Code,
    Generic,
}

impl FileIconKind {
    fn from_filename(name: &str) -> Self {
        let ext = name
            .rsplit_once('.')
            .map(|(_, e)| e.trim().to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "pdf" => Self::Pdf,
            "doc" | "docx" | "rtf" | "odt" | "pages" => Self::Word,
            "xls" | "xlsx" | "csv" | "ods" | "numbers" => Self::Sheet,
            "ppt" | "pptx" | "odp" | "key" => Self::Slide,
            "png" => Self::ImagePng,
            "webp" => Self::ImageWebp,
            "jpg" | "jpeg" | "gif" | "bmp" | "svg" | "heic" | "ico" | "tiff" | "tif" => Self::Image,
            "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "opus" => Self::Audio,
            "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" => Self::Video,
            "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" => Self::Archive,
            "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "json" | "toml" | "yaml" | "yml"
            | "html" | "css" | "md" | "txt" | "xml" | "sql" | "sh" | "ps1" | "bat" | "c"
            | "cpp" | "h" | "go" | "java" | "kt" => Self::Code,
            _ => Self::Generic,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Music = 0,
    Notifications = 1,
    Transfer = 2,
    Focus = 3,
    Capture = 4,
    Controls = 5,
    Ai = 6,
    Settings = 7,
}

impl Tab {
    pub const ALL: [Tab; 8] = [
        Tab::Music,
        Tab::Notifications,
        Tab::Transfer,
        Tab::Focus,
        Tab::Capture,
        Tab::Controls,
        Tab::Ai,
        Tab::Settings,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn next(self, dir: i32) -> Tab {
        let len = Self::ALL.len() as i32;
        let idx = ((self.index() as i32 + dir).rem_euclid(len)) as usize;
        Self::ALL[idx]
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    SelectTab(Tab),
    TogglePin,
    Collapse,
    OpenWebApp,
    ClearNotifications,
    DismissToast,
    CopyToast,
    SetFocusPreset(i32),
    FocusCustomField,
    ApplyCustomFocus,
    ToggleTimer,
    ResetTimer,
    TogglePair,
    StartDirectOffline,
    ToggleDirectQrStep,
    CycleIp,
    CopyPairLink,
    SetTransferSub(u8),
    PickFiles,
    OpenFile(String, String),
    CopyFile(String, String),
    ShareFile(String),
    SaveFile(String, String),
    DeleteFile(String, String),
    FocusNoteField,
    SendNote,
    DeleteNote(String),
    CopyText(String),
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    SeekBar,
    ImportLrc,
    OffsetLrc(i32),
    CycleLyricCandidate,
    ToggleLyricsTranslate,
    VolDown,
    VolMute,
    VolUp,
    CaptureFullScreen,
    SnipArea,
    RecordArea,
    OpenPicturesFolder,
    SetControlSub(u8),
    SelectAudioOutput(String),
    RefreshAudioOutputs,
    ToggleVoiceType,
    InstallVoiceAi,
    CycleVoiceLang,
    ClearVoiceHistory,
    ToggleMicMute,
    RunPingTest,
    CyclePingHost,
    PowerAction(&'static str),
    WinShortcut(&'static str),
    ClipCapture,
    ClipOtp,
    ClipClear,
    SetConvertQuality(u8),
    RunFileConvert(&'static str),
    OpenConvertFolder,
    SetAiProvider(&'static str),
    CycleAiProvider,
    PasteAiKey,
    ClearAiKey,
    OpenAiKeyUrl,
    FocusAiPrompt,
    SendAiPrompt,
    AiClipboardAction(&'static str),
    CopyAiAnswer,
    ClearAiChat,
    OpenDownloadsFolder,
    CopyMcpConfig,
    ToggleShape,
    CycleGlassTheme,
    CycleMonitorMode,
    ToggleLanguage,
    ToggleAutoLyrics,
    ToggleLyricKaraoke,
    ToggleClockIdle,
    ToggleClockDate,
    ToggleDownloadsPill,
    ToggleMirrorPcNotifs,
    ToggleAutoPeek,
    ToggleAutoStart,
    ToggleHudOsd,
    ToggleSysPill,
    ToggleFullscreenHide,
    ToggleSilent,
    ToggleAutoBreak,
    CheckUpdate,
    InstallUpdate,
    OpenReleasePage,
    OpenGithub,
    OpenGithubIssues,
    OpenSupport,
    StartTour,
    TourNext,
    TourPrev,
    TourSkip,
    TourFinish,
    DismissUpdateBanner,
    SnoozeUpdateBanner,
    ImportJson,
    ExportJson,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFieldId {
    FocusCustom,
    TransferNote,
    AiPrompt,
}

#[derive(Clone, Debug)]
pub struct HitTarget {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: Action,
}

#[derive(Clone, Debug)]
pub struct ShelfFileView {
    pub id: String,
    pub name: String,
    pub bytes: u64,
    pub incoming: bool,
    pub shared: bool,
}

#[derive(Clone, Debug)]
pub struct ShelfNoteView {
    pub id: String,
    pub incoming: bool,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct DownloadView {
    pub name: String,
    pub bytes: u64,
    pub speed_bps: u64,
}

#[derive(Clone, Debug)]
pub enum HudKind {
    Volume { pct: u8, muted: bool },
    Brightness { pct: u8 },
    Charger { pct: u8, charging: bool },
    AudioDevice { name: String, battery_pct: Option<u8>, is_bluetooth: bool },
}

#[derive(Clone, Debug, Default)]
pub enum VoiceUiState {
    #[default]
    Idle,
    Installing { pct: u8, stage: String },
    Recording { elapsed_sec: f32, level: f32 },
    Transcribing,
    Error(String),
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct AgentActivity {
    pub title: String,
    pub detail: Option<String>,
    pub progress: Option<u8>,
}

#[derive(Clone, Debug)]
pub enum PingStatus {
    Idle,
    Testing,
    Ok(u32),
    Err(String),
}

#[derive(Clone, Debug)]
pub struct ToastState {
    pub badge: String,
    pub sender: String,
    pub body: String,
    pub copy_text: String,
}

#[derive(Clone, Debug)]
pub struct UpdateBannerState {
    pub version: String,
    pub current_version: String,
    pub notes: String,
    pub downloading: Option<u8>,
    pub can_install: bool,
}

#[derive(Clone, Debug)]
pub struct NotificationEntry {
    pub badge: String,
    pub sender: String,
    pub body: String,
    pub time: String,
    pub kind: String,
    pub copy_text: String,
}

#[derive(Clone, Debug, Default)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(UpdateCheckResult),
    Downloading(u8),
    Error(String),
}

pub struct IslandViewModel {
    pub config: UiConfig,
    pub active_tab: Tab,
    pub expanded: bool,
    pub pinned: bool,
    pub hovered_capsule: bool,
    pub pressed_capsule: bool,
    pub hover_pos: Option<(f32, f32)>,
    pub scroll_y: f32,

    pub cur_w: f32,
    pub cur_h: f32,
    pub cur_r: f32,
    pub cur_y: f32,
    pub peek_retracted: bool,
    pub content_alpha: f32,
    pub tab_anim: f32,

    pub toast: Option<ToastState>,
    pub tour_step: Option<u8>,
    pub update_banner: Option<UpdateBannerState>,
    pub notifications: Vec<NotificationEntry>,
    pub unread_notifications: usize,
    pub pc_notif_access_denied: bool,
    pub hud: Option<HudKind>,
    pub agent_activity: Option<AgentActivity>,
    pub notice: Option<String>,

    pub clock_text: String,
    pub memory: MemoryMetrics,
    pub sys: SystemStats,
    pub ping_host: &'static str,
    pub ping_status: PingStatus,
    pub pending_power_confirm: Option<&'static str>,
    pub battery_pct: Option<u8>,
    pub battery_charging: bool,
    pub mic_muted: Option<bool>,
    pub privacy: PrivacyUsage,
    pub audio_outputs: Vec<AudioOutputDevice>,
    pub monitor_count: usize,
    pub voice_ai_ready: bool,
    pub voice_state: VoiceUiState,
    pub voice_last_text: Option<String>,
    pub voice_history: Vec<String>,
    pub voice_lang: &'static str,

    pub timer_seconds: i32,
    pub timer_running: bool,
    pub timer_is_break: bool,
    pub editing_custom_focus: bool,
    pub custom_focus_text: String,

    pub media: MediaSnapshot,
    pub scrub_preview_ratio: Option<f32>,
    pub album_rgba: Option<(u32, u32, Vec<u8>)>,
    pub prev_album_rgba: Option<(u32, u32, Vec<u8>)>,
    pub track_anim: f32,
    pub ambient_accent_cur: (f32, f32, f32),
    pub ambient_accent_target: (f32, f32, f32),
    pub raw_accent_cur: (f32, f32, f32),
    pub raw_accent_target: (f32, f32, f32),
    pub ambient_mix_cur: f32,
    pub ambient_mix_target: f32,
    pub eq_phase: f32,
    pub lyrics: Vec<LyricLine>,
    pub lyric_candidates: Vec<LyricCandidate>,
    pub lyric_candidate_idx: usize,
    pub lyric_translations: Vec<String>,
    pub lyric_translating: bool,
    pub lyrics_loading: bool,
    pub lyric_offset: f64,
    pub lyric_active_idx: Option<usize>,
    pub lyric_prev_idx: Option<usize>,
    pub lyric_prev_text: String,
    pub lyric_scroll: f32,
    pub lyric_scroll_vel: f32,
    pub lyric_anim: f32,
    pub lyric_karaoke_cur: f32,
    pub lyric_pill_w: f32,

    pub pairing_key: Option<String>,
    pub phone_port: u16,
    pub addresses: Vec<String>,
    pub selected_ip: Option<String>,
    pub direct_ap: Option<crate::win_wifidirect::DirectApInfo>,
    pub direct_starting: bool,
    pub direct_qr_step: u8,
    pub qr_side: usize,
    pub qr_cells: Vec<bool>,
    pub transfer_sub: u8,
    pub files: Vec<ShelfFileView>,
    pub notes: Vec<ShelfNoteView>,
    pub transfer_status: String,
    pub note_draft: String,

    pub capture_status: String,

    pub control_sub: u8,
    pub clips: Vec<String>,
    pub downloads: Vec<DownloadView>,
    pub convert_quality: u8,
    pub convert_busy: bool,
    pub convert_status: String,
    pub convert_out_dir: Option<std::path::PathBuf>,

    pub ai_prompt: String,
    pub ai_messages: Vec<(bool, String)>,
    pub ai_busy: bool,
    pub ai_error: String,
    pub ai_scroll: f32,

    pub focused_field: Option<TextFieldId>,

    pub update_status: UpdateStatus,
}

impl IslandViewModel {
    pub fn new(config: UiConfig) -> Self {
        let focus_sec = config.focus_minutes.clamp(1, 180) * 60;
        let focus_str = config.focus_minutes.to_string();
        let cur_y = if config.notch_mode { 0.0 } else { 4.0 };
        let initial_clock = format_idle_clock_label(
            crate::win_system::local_time(),
            config.clock_show_date,
            config.is_en(),
        );
        let (init_idle_w, init_idle_h) = if config.show_sys_pill {
            if config.show_clock_idle {
                (256.0, 34.0)
            } else {
                (208.0, 34.0)
            }
        } else if !config.show_clock_idle {
            (86.0, 26.0)
        } else if config.clock_show_date {
            (IDLE_DATE_W, IDLE_H)
        } else {
            (IDLE_W, IDLE_H)
        };
        Self {
            config,
            active_tab: Tab::Music,
            expanded: false,
            pinned: false,
            hovered_capsule: false,
            pressed_capsule: false,
            hover_pos: None,
            scroll_y: 0.0,
            cur_w: init_idle_w,
            cur_h: init_idle_h,
            cur_r: init_idle_h * 0.5,
            cur_y,
            peek_retracted: false,
            content_alpha: 0.0,
            tab_anim: 1.0,
            toast: None,
            tour_step: None,
            update_banner: None,
            notifications: Vec::new(),
            unread_notifications: 0,
            pc_notif_access_denied: false,
            hud: None,
            agent_activity: None,
            notice: None,
            clock_text: initial_clock,
            memory: MemoryMetrics::default(),
            sys: SystemStats::default(),
            ping_host: "1.1.1.1",
            ping_status: PingStatus::Idle,
            pending_power_confirm: None,
            battery_pct: None,
            battery_charging: false,
            mic_muted: None,
            privacy: PrivacyUsage::default(),
            audio_outputs: Vec::new(),
            monitor_count: 1,
            voice_ai_ready: false,
            voice_state: VoiceUiState::Idle,
            voice_last_text: None,
            voice_history: Vec::new(),
            voice_lang: "auto",
            timer_seconds: focus_sec,
            timer_running: false,
            timer_is_break: false,
            editing_custom_focus: false,
            custom_focus_text: focus_str,
            media: MediaSnapshot::default(),
            scrub_preview_ratio: None,
            album_rgba: None,
            prev_album_rgba: None,
            track_anim: 1.0,
            ambient_accent_cur: IDLE_AMBIENT_RGB,
            ambient_accent_target: IDLE_AMBIENT_RGB,
            raw_accent_cur: IDLE_RAW_RGB,
            raw_accent_target: IDLE_RAW_RGB,
            ambient_mix_cur: 0.0,
            ambient_mix_target: 0.0,
            eq_phase: 0.0,
            lyrics: Vec::new(),
            lyric_candidates: Vec::new(),
            lyric_candidate_idx: 0,
            lyric_translations: Vec::new(),
            lyric_translating: false,
            lyrics_loading: false,
            lyric_offset: 0.0,
            lyric_active_idx: None,
            lyric_prev_idx: None,
            lyric_prev_text: String::new(),
            lyric_scroll: 0.0,
            lyric_scroll_vel: 0.0,
            lyric_anim: 1.0,
            lyric_karaoke_cur: 0.0,
            lyric_pill_w: ACTIVE_W,
            pairing_key: None,
            phone_port: 0,
            addresses: Vec::new(),
            selected_ip: None,
            direct_ap: None,
            direct_starting: false,
            direct_qr_step: 0,
            qr_side: 0,
            qr_cells: Vec::new(),
            transfer_sub: 0,
            files: Vec::new(),
            notes: Vec::new(),
            transfer_status: String::new(),
            note_draft: String::new(),
            capture_status: String::new(),
            control_sub: 0,
            clips: Vec::new(),
            downloads: Vec::new(),
            convert_quality: 70,
            convert_busy: false,
            convert_status: String::new(),
            convert_out_dir: None,
            ai_prompt: String::new(),
            ai_messages: Vec::new(),
            ai_busy: false,
            ai_error: String::new(),
            ai_scroll: 0.0,
            focused_field: None,
            update_status: UpdateStatus::Idle,
        }
    }

    pub fn voice_is_active(&self) -> bool {
        matches!(
            self.voice_state,
            VoiceUiState::Recording { .. }
                | VoiceUiState::Transcribing
                | VoiceUiState::Installing { .. }
        )
    }

    pub fn sync_album_accent_target(&mut self, snap_immediate: bool) {
        if self.album_rgba.is_some() {
            let raw_u8 = extract_album_accent(&self.album_rgba);
            self.raw_accent_target = (raw_u8.0 as f32, raw_u8.1 as f32, raw_u8.2 as f32);
            self.ambient_accent_target = boost_vibrant(raw_u8);
            self.ambient_mix_target = 1.0;
        } else if !self.media.available {
            self.raw_accent_target = IDLE_RAW_RGB;
            self.ambient_accent_target = IDLE_AMBIENT_RGB;
            self.ambient_mix_target = 0.0;
        }
        // When media.available is true but album_rgba is temporarily None (cover loading mid-skip),
        // hold the previous target color so we dissolve directly from Song A -> Song B without flashing blue.
        if snap_immediate {
            self.ambient_accent_cur = self.ambient_accent_target;
            self.raw_accent_cur = self.raw_accent_target;
            self.ambient_mix_cur = self.ambient_mix_target;
        }
    }

    pub fn is_accent_transitioning(&self) -> bool {
        let diff3 = |a: (f32, f32, f32), b: (f32, f32, f32)| -> f32 {
            (a.0 - b.0).abs().max((a.1 - b.1).abs()).max((a.2 - b.2).abs())
        };
        diff3(self.ambient_accent_cur, self.ambient_accent_target) >= 0.45
            || diff3(self.raw_accent_cur, self.raw_accent_target) >= 0.45
            || (self.ambient_mix_cur - self.ambient_mix_target).abs() >= 0.004
            || self.track_anim < 0.999
    }

    pub fn advance_accent_anim(&mut self, dt: f32) -> bool {
        if !self.is_accent_transitioning() {
            return false;
        }
        let dt_c = dt.clamp(0.0, 0.08);
        let k = 1.0 - (-dt_c * 4.8).exp();
        self.ambient_accent_cur = step_color_linear(self.ambient_accent_cur, self.ambient_accent_target, k);
        self.raw_accent_cur = step_color_linear(self.raw_accent_cur, self.raw_accent_target, k);
        self.ambient_mix_cur += (self.ambient_mix_target - self.ambient_mix_cur) * k;
        if self.track_anim < 1.0 {
            self.track_anim = (self.track_anim + dt_c / 0.30).min(1.0);
            if self.track_anim >= 0.999 {
                self.track_anim = 1.0;
                self.prev_album_rgba = None;
            }
        }
        if !self.is_accent_transitioning() {
            self.ambient_accent_cur = self.ambient_accent_target;
            self.raw_accent_cur = self.raw_accent_target;
            self.ambient_mix_cur = self.ambient_mix_target;
            self.track_anim = 1.0;
            self.prev_album_rgba = None;
        }
        true
    }

    pub fn current_raw_accent(&self) -> (u8, u8, u8) {
        (
            self.raw_accent_cur.0.round().clamp(0.0, 255.0) as u8,
            self.raw_accent_cur.1.round().clamp(0.0, 255.0) as u8,
            self.raw_accent_cur.2.round().clamp(0.0, 255.0) as u8,
        )
    }

    pub fn has_privacy_active(&self) -> bool {
        self.privacy.cam_in_use || (self.privacy.mic_in_use && self.mic_muted != Some(true))
    }

    pub fn has_compact_activity(&self) -> bool {
        self.hud.is_some()
            || self.voice_is_active()
            || self.agent_activity.is_some()
            || (self.config.show_downloads_pill && !self.downloads.is_empty())
            || (self.media.available && (self.media.playing || !self.media.title.is_empty()))
            || self.timer_running
            || self.pairing_key.is_some()
            || self.mic_muted == Some(true)
            || self.has_privacy_active()
            || self.config.show_sys_pill
    }

    pub fn expanded_size(&self) -> (f32, f32, f32) {
        match self.active_tab {
            Tab::Music => {
                if !self.lyrics.is_empty() && self.config.lyrics_translate {
                    (418.0, 234.0, 42.0)
                } else if !self.lyrics.is_empty() {
                    (408.0, 214.0, 42.0)
                } else {
                    (408.0, 198.0, 42.0)
                }
            }
            Tab::Notifications => (492.0, 326.0, 36.0),
            Tab::Focus => (408.0, 198.0, 42.0),
            Tab::Capture => (442.0, 198.0, 42.0),
            Tab::Controls => {
                if self.control_sub == 0 {
                    (496.0, 294.0, 38.0)
                } else {
                    (496.0, 260.0, 38.0)
                }
            }
            Tab::Ai => (500.0, 326.0, 36.0),
            Tab::Transfer => (498.0, 266.0, 36.0),
            Tab::Settings => (498.0, 340.0, 36.0),
        }
    }

    pub fn has_overlay(&self) -> bool {
        self.tour_step.is_some() || self.update_banner.is_some() || self.toast.is_some()
    }

    pub fn overlay_size(&self) -> (f32, f32, f32) {
        if let Some(step) = self.tour_step {
            if step == 0 {
                (452.0, 126.0, 34.0)
            } else if step >= 4 {
                (476.0, 158.0, 34.0)
            } else {
                (460.0, 148.0, 34.0)
            }
        } else if self.update_banner.is_some() {
            (444.0, 128.0, 32.0)
        } else {
            (TOAST_W, TOAST_H, 26.0)
        }
    }

    pub fn current_lyric_translation(&self) -> Option<&str> {
        if !self.config.lyrics_translate {
            return None;
        }
        let (idx, _, _) = self.current_lyric_info()?;
        let tr = self.lyric_translations.get(idx)?.trim();
        if tr.is_empty() { None } else { Some(tr) }
    }

    pub fn is_mini_compact(&self) -> bool {
        self.peek_retracted
            && !self.expanded
            && !self.has_overlay()
            && self.hud.is_none()
            && !self.voice_is_active()
    }

    pub fn target_y(&self) -> f32 {
        if self.config.notch_mode || self.is_mini_compact() {
            0.0
        } else {
            4.0
        }
    }

    pub fn compact_base_size(&self) -> (f32, f32) {
        if let Some(ref hud) = self.hud {
            match hud {
                HudKind::AudioDevice { .. } => (276.0, HUD_H),
                _ => (HUD_W, HUD_H),
            }
        } else if matches!(self.voice_state, VoiceUiState::Recording { .. }) {
            (268.0, 38.0)
        } else if self.voice_is_active() {
            (236.0, 36.0)
        } else if self.is_mini_compact() {
            if self.agent_activity.is_some() || (self.config.show_downloads_pill && !self.downloads.is_empty()) {
                (82.0, MINI_ACTIVE_H)
            } else if self.media.available && (self.media.playing || !self.media.title.is_empty()) {
                (MINI_ACTIVE_W, MINI_ACTIVE_H)
            } else if self.timer_running {
                (84.0, 13.0)
            } else if self.pairing_key.is_some()
                || self.mic_muted == Some(true)
                || self.has_privacy_active()
            {
                (72.0, MINI_ACTIVE_H)
            } else {
                (MINI_IDLE_W, MINI_IDLE_H)
            }
        } else if self.agent_activity.is_none()
            && !(self.config.show_downloads_pill && !self.downloads.is_empty())
            && self.media.available
            && self.media.playing
            && !self.lyrics.is_empty()
        {
            let lh = if self.current_lyric_translation().is_some() {
                LYRIC_PILL_TR_H
            } else {
                LYRIC_PILL_H
            };
            (self.lyric_pill_w.clamp(220.0, LYRIC_PILL_MAX_W), lh)
        } else if self.agent_activity.is_some()
            || (self.config.show_downloads_pill && !self.downloads.is_empty())
            || (self.media.available && (self.media.playing || !self.media.title.is_empty()))
            || self.timer_running
            || self.pairing_key.is_some()
            || self.mic_muted == Some(true)
            || self.has_privacy_active()
        {
            (ACTIVE_W, ACTIVE_H)
        } else if self.config.show_sys_pill {
            if self.config.show_clock_idle {
                (256.0, 34.0)
            } else {
                (208.0, 34.0)
            }
        } else if !self.config.show_clock_idle {
            (86.0, 26.0)
        } else if self.config.clock_show_date {
            (IDLE_DATE_W, IDLE_H)
        } else {
            (IDLE_W, IDLE_H)
        }
    }

    pub fn target_size(&self) -> (f32, f32) {
        if self.expanded {
            let (w, h, _) = self.expanded_size();
            (w, h)
        } else if self.has_overlay() {
            let (w, h, _) = self.overlay_size();
            (w, h)
        } else {
            let (bw, bh) = self.compact_base_size();
            if self.is_mini_compact() {
                if self.pressed_capsule {
                    (bw - 4.0, (bh - 1.0).max(9.0))
                } else if self.hovered_capsule {
                    (bw + 6.0, bh + 2.0)
                } else {
                    (bw, bh)
                }
            } else if self.pressed_capsule {
                (bw - 6.0, bh - 1.5)
            } else if self.hovered_capsule {
                (bw + 14.0, bh + 2.5)
            } else {
                (bw, bh)
            }
        }
    }

    pub fn current_lyric_info(&self) -> Option<(usize, &str, f32)> {
        if self.lyrics.is_empty() {
            return None;
        }
        let t = self.media.position + self.config.lyric_global_offset + self.lyric_offset;
        let t_switch = t + 0.12;
        let mut idx = None;
        for (i, line) in self.lyrics.iter().enumerate() {
            if line.seconds <= t_switch {
                idx = Some(i);
            } else {
                break;
            }
        }
        let i = idx?;
        let start = self.lyrics[i].seconds;
        let end = self
            .lyrics
            .get(i + 1)
            .map(|l| l.seconds)
            .unwrap_or_else(|| (start + 4.2).max(self.media.duration.min(start + 6.0)));
        let prog = if self.config.lyric_karaoke {
            self.lyrics[i].karaoke_progress(t, end)
        } else {
            // Crisp 0.28s luminous wave entrance on beat
            ((t - start) / 0.28).clamp(0.0, 1.0) as f32
        };
        Some((i, self.lyrics[i].text.as_str(), prog))
    }

    pub fn lyric_wait_info(&self) -> Option<(f32, f32)> {
        if self.lyrics.is_empty() {
            return None;
        }
        let t = self.media.position + self.config.lyric_global_offset + self.lyric_offset;
        let first_t = self.lyrics[0].seconds;
        if t + 0.12 < first_t && first_t >= 1.0 {
            let rem = (first_t - t).max(0.0) as f32;
            let prog = (t / first_t.max(0.5)).clamp(0.0, 1.0) as f32;
            return Some((prog, rem));
        }
        if let Some((i, txt, prog)) = self.current_lyric_info() {
            if is_instrumental_lyric(txt) {
                let next_t = self
                    .lyrics
                    .get(i + 1)
                    .map(|l| l.seconds)
                    .unwrap_or(self.media.duration.max(t + 3.0));
                let rem = (next_t - t).max(0.0) as f32;
                return Some((prog, rem));
            }
        }
        None
    }

    pub fn advance_lyric_anim(&mut self, dt: f32) -> bool {
        let cur_info = self.current_lyric_info().map(|(i, _, p)| (i, p));
        let cur_idx = cur_info.map(|(i, _)| i);
        let target_prog = cur_info.map(|(_, p)| p).unwrap_or(0.0);
        let mut active_motion = false;
        if cur_idx != self.lyric_active_idx {
            let prev_idx = self.lyric_active_idx;
            self.lyric_prev_idx = prev_idx;
            if let Some(prev_i) = prev_idx {
                if let Some(prev_line) = self.lyrics.get(prev_i) {
                    self.lyric_prev_text = prev_line.text.clone();
                }
            } else {
                self.lyric_prev_text.clear();
            }
            let forward = match (prev_idx, cur_idx) {
                (Some(p), Some(c)) => c >= p,
                _ => true,
            };
            self.lyric_active_idx = cur_idx;
            self.lyric_scroll = if forward { 1.0 } else { -1.0 };
            self.lyric_scroll_vel = 0.0;
            self.lyric_anim = 0.0;
            self.lyric_karaoke_cur = target_prog.min(0.06);
            active_motion = true;
        } else {
            // Silky frame-rate-independent liquid filter for karaoke progress sweep
            let dt_c = dt.clamp(0.0, 0.08);
            let diff = target_prog - self.lyric_karaoke_cur;
            if diff.abs() > 0.35 {
                // Hard seek within same line -> snap smoothly
                self.lyric_karaoke_cur = target_prog;
            } else if diff > 0.0004 || diff < -0.04 {
                let k = 1.0 - (-dt_c * 24.0).exp();
                self.lyric_karaoke_cur = (self.lyric_karaoke_cur + diff * k).clamp(0.0, 1.0);
            }
        }
        if self.lyric_scroll != 0.0 || self.lyric_scroll_vel != 0.0 {
            let steps = ((dt / 0.002).ceil() as usize).clamp(1, 14);
            let sub = dt / steps as f32;
            for _ in 0..steps {
                // Snappy Apple Music critically-damped spring (~220ms settle, zero overshoot)
                let acc = -self.lyric_scroll * 360.0 - self.lyric_scroll_vel * 37.9;
                self.lyric_scroll_vel += acc * sub;
                self.lyric_scroll += self.lyric_scroll_vel * sub;
            }
            if self.lyric_scroll.abs() < 0.002 && self.lyric_scroll_vel.abs() < 0.02 {
                self.lyric_scroll = 0.0;
                self.lyric_scroll_vel = 0.0;
            } else {
                active_motion = true;
            }
        }
        self.lyric_anim = (1.0 - self.lyric_scroll.abs()).clamp(0.0, 1.0);
        active_motion
    }
}

fn is_instrumental_lyric(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return true;
    }
    t.chars()
        .all(|c| c.is_whitespace() || matches!(c, '♪' | '♫' | '🎵' | '🎶' | '•' | '.' | '-' | '~' | '…' | '(' | ')'))
}

#[inline]
fn is_cjk_syllable(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF
    )
}

pub const MINI_IDLE_W: f32 = 58.0;
pub const MINI_IDLE_H: f32 = 11.0;
pub const MINI_ACTIVE_W: f32 = 78.0;
pub const MINI_ACTIVE_H: f32 = 12.0;
pub const IDLE_W: f32 = 114.0;
pub const IDLE_DATE_W: f32 = 166.0;
pub const IDLE_H: f32 = 34.0;
pub const HUD_W: f32 = 268.0;
pub const HUD_H: f32 = 36.0;
pub const ACTIVE_W: f32 = 286.0;
pub const LYRIC_PILL_MAX_W: f32 = 368.0;
pub const LYRIC_PILL_H: f32 = 36.0;
pub const LYRIC_PILL_TR_H: f32 = 46.0;
pub const ACTIVE_H: f32 = 36.0;
pub const TOAST_W: f32 = 388.0;
pub const TOAST_H: f32 = 80.0;
pub const EXPANDED_W: f32 = 536.0;
pub const EXPANDED_H: f32 = 368.0;
pub const SHADOW_PAD_X: f32 = 28.0;
pub const SHADOW_PAD_BOTTOM: f32 = 34.0;
pub const FIXED_CANVAS_W: f32 = EXPANDED_W + SHADOW_PAD_X * 2.0 + 40.0;

const C_BLACK: (u8, u8, u8, u8) = (0, 0, 0, 255);
const C_SURFACE: (u8, u8, u8, u8) = (255, 255, 255, 20);
const C_SURFACE_HOVER: (u8, u8, u8, u8) = (255, 255, 255, 34);
const C_SURFACE_SOFT: (u8, u8, u8, u8) = (255, 255, 255, 13);
const C_WHITE: (u8, u8, u8, u8) = (255, 255, 255, 240);
const C_PURE_WHITE: (u8, u8, u8, u8) = (255, 255, 255, 255);
const C_SECONDARY: (u8, u8, u8, u8) = (255, 255, 255, 142);
const C_MUTED: (u8, u8, u8, u8) = (255, 255, 255, 82);
const C_HAIRLINE: (u8, u8, u8, u8) = (255, 255, 255, 18);
const C_BLUE: (u8, u8, u8, u8) = (10, 132, 255, 255);
const C_ORANGE: (u8, u8, u8, u8) = (255, 159, 10, 255);
const C_RED: (u8, u8, u8, u8) = (255, 69, 58, 255);

#[derive(Hash, PartialEq, Eq, Clone, Copy)]
enum FontWeight {
    Regular,
    Medium,
    LyricSoft,
    Bold,
}

#[derive(Hash, PartialEq, Eq, Clone, Copy)]
struct GlyphKey {
    weight: FontWeight,
    px_x4: u16,
    ch: char,
}

struct CachedGlyph {
    metrics: fontdue::Metrics,
    bitmap: Vec<u8>,
}

struct CachedBgraLayer {
    w: u32,
    h: u32,
    dpi: f32,
    bgra: Vec<u8>,
}

pub struct IslandRenderer {
    font_reg: fontdue::Font,
    font_med: fontdue::Font,
    font_semi: fontdue::Font,
    font_bold: fontdue::Font,
    glyphs: HashMap<GlyphKey, CachedGlyph>,
    mark_rgba: (u32, u32, Vec<u8>),
    pixmap: Option<Pixmap>,
    compact_cache: Option<CachedBgraLayer>,
    compact_dirty: bool,
    expanded_cache: Option<CachedBgraLayer>,
    expanded_hits: Vec<HitTarget>,
    expanded_dirty: bool,
    toast_cache: Option<CachedBgraLayer>,
    toast_hits: Vec<HitTarget>,
    toast_dirty: bool,
    prev_dirty_px: Option<(i32, i32, i32, i32)>,
    local_hover: Option<(f32, f32)>,
}

impl IslandRenderer {
    pub fn new() -> Self {
        let settings = fontdue::FontSettings {
            scale: 36.0,
            ..Default::default()
        };
        let font_reg = fontdue::Font::from_bytes(INTER_REG, settings).expect("Inter Regular");
        let font_med = fontdue::Font::from_bytes(INTER_MED, settings).expect("Inter Medium");
        let font_semi = fontdue::Font::from_bytes(INTER_SEMI, settings).expect("Inter SemiBold");
        let font_bold = fontdue::Font::from_bytes(INTER_BOLD, settings).expect("Inter Bold");

        let mark_img = image::load_from_memory(LUNARE_MARK_PNG)
            .expect("Lunare mark PNG")
            .to_rgba8();
        let mark_rgba = (mark_img.width(), mark_img.height(), mark_img.into_raw());

        Self {
            font_reg,
            font_med,
            font_semi,
            font_bold,
            glyphs: HashMap::with_capacity(224),
            mark_rgba,
            pixmap: None,
            compact_cache: None,
            compact_dirty: true,
            expanded_cache: None,
            expanded_hits: Vec::with_capacity(48),
            expanded_dirty: true,
            toast_cache: None,
            toast_hits: Vec::with_capacity(8),
            toast_dirty: true,
            prev_dirty_px: None,
            local_hover: None,
        }
    }

    pub fn invalidate_all(&mut self) {
        self.compact_dirty = true;
        self.expanded_dirty = true;
        self.toast_dirty = true;
    }

    pub fn invalidate_compact(&mut self) {
        self.compact_dirty = true;
    }

    pub fn invalidate_expanded(&mut self) {
        self.expanded_dirty = true;
    }

    pub fn invalidate_overlay(&mut self) {
        self.toast_dirty = true;
    }

    pub fn reset_dirty_rect(&mut self) {
        self.prev_dirty_px = None;
    }

    pub fn measure_lyric_pill_w(&mut self, text: &str, dpi_scale: f32) -> f32 {
        let s = dpi_scale.max(1.0);
        let text_w = self.measure_text_w(text, 13.0 * s, FontWeight::Bold, -0.015) / s;
        (text_w + 84.0).clamp(224.0, LYRIC_PILL_MAX_W)
    }

    pub fn warm_expanded_cache(&mut self, vm: &IslandViewModel, dpi_scale: f32, mode: CanvasMode) {
        let s = dpi_scale;
        let (exp_w, exp_h, _) = vm.expanded_size();
        let need_ew = ((exp_w * s).round() as u32).max(16);
        let need_eh = ((exp_h * s).round() as u32).max(16);
        if self.expanded_dirty
            || self.expanded_cache.as_ref().is_none_or(|c| {
                (c.dpi - s).abs() > 0.01 || c.w != need_ew || c.h != need_eh
            })
        {
            let (log_w, _) = Self::canvas_size(vm, mode);
            let cx = (log_w - exp_w) * 0.5;
            let cy = vm.target_y();
            self.rebuild_expanded_cache(vm, s, cx, cy);
        }
    }

    pub fn drop_inactive_caches(&mut self) {
        self.pixmap = None;
        self.expanded_cache = None;
        self.expanded_dirty = true;
        self.toast_cache = None;
        self.toast_dirty = true;
        if self.glyphs.len() > 220 {
            self.glyphs.clear();
            self.glyphs.shrink_to_fit();
        }
    }

    pub fn compact_buffers(&mut self) {
        self.drop_inactive_caches();
        self.prev_dirty_px = None;
    }

    pub fn canvas_size(vm: &IslandViewModel, mode: CanvasMode) -> (f32, f32) {
        let top_pad = if vm.config.notch_mode { 0.0 } else { 4.0 };
        match mode {
            CanvasMode::Full => (
                FIXED_CANVAS_W.ceil(),
                (EXPANDED_H + top_pad + SHADOW_PAD_BOTTOM + 24.0).ceil(),
            ),
            CanvasMode::LyricsStrip => (
                (LYRIC_PILL_MAX_W + SHADOW_PAD_X * 2.0 + 16.0).ceil(),
                (LYRIC_PILL_TR_H.max(vm.cur_h) + top_pad + SHADOW_PAD_BOTTOM + 4.0).ceil(),
            ),
            CanvasMode::Compact => {
                if vm.is_mini_compact() {
                    ((vm.cur_w + 16.0).ceil(), (vm.cur_y + vm.cur_h + 6.0).ceil())
                } else {
                    (
                        (vm.cur_w + SHADOW_PAD_X * 2.0).ceil(),
                        (vm.cur_y + vm.cur_h + SHADOW_PAD_BOTTOM).ceil(),
                    )
                }
            }
        }
    }

    pub fn capsule_rect(vm: &IslandViewModel, mode: CanvasMode) -> (f32, f32, f32, f32) {
        let (log_w, _) = Self::canvas_size(vm, mode);
        let cx = (log_w - vm.cur_w) * 0.5;
        (cx, vm.cur_y, vm.cur_w, vm.cur_h)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn compose_apple_frame_bgra(
        &mut self,
        vm: &IslandViewModel,
        dpi_scale: f32,
        mode: CanvasMode,
        dst_bgra: &mut [u8],
        fb_w: u32,
        fb_h: u32,
        hits: &mut Vec<HitTarget>,
    ) -> (f32, f32) {
        hits.clear();
        let (log_w, log_h) = Self::canvas_size(vm, mode);
        let (_, cy, cw, ch) = Self::capsule_rect(vm, mode);
        let radius = vm.cur_r.clamp(4.0, (ch * 0.5).max(4.0));
        let s = dpi_scale;
        let cx = (fb_w as f32 / s - cw) * 0.5;

        let (exp_w, exp_h, _) = vm.expanded_size();
        let (cmp_w, cmp_h) = vm.compact_base_size();
        let base_h = cmp_h.max(IDLE_H);
        let morph = if !vm.expanded && (ch - cmp_h).abs() <= 4.5 && ch <= LYRIC_PILL_TR_H + 6.0 {
            0.0
        } else {
            ((ch - base_h) / (exp_h - base_h).max(1.0)).clamp(0.0, 1.0)
        };
        let show_toast = !vm.expanded && vm.has_overlay();
        let (ov_w, ov_h, _) = vm.overlay_size();

        let (cache_cw_log, cache_ch_log) = if !vm.expanded
            && !show_toast
            && morph == 0.0
            && vm.hud.is_none()
            && !vm.voice_is_active()
        {
            (cw.max(48.0), ch.max(9.0))
        } else {
            (cmp_w, cmp_h)
        };
        let need_cw = ((cache_cw_log * s).round() as u32).max(16);
        let need_ch = ((cache_ch_log * s).round() as u32).max(8);

        if show_toast {
            let need_ow = ((ov_w * s).round() as u32).max(16);
            let need_oh = ((ov_h * s).round() as u32).max(16);
            if self.toast_dirty
                || self.toast_cache.as_ref().is_none_or(|c| {
                    (c.dpi - s).abs() > 0.01 || c.w != need_ow || c.h != need_oh
                })
            {
                self.rebuild_toast_cache(vm, s, cx, cy);
            }
        } else if morph < 0.48 {
            if self.compact_dirty
                || self.compact_cache.as_ref().is_none_or(|c| {
                    (c.dpi - s).abs() > 0.01 || c.w != need_cw || c.h != need_ch
                })
            {
                self.rebuild_compact_cache(vm, s, cache_cw_log, cache_ch_log);
            }
        }
        let need_ew = ((exp_w * s).round() as u32).max(16);
        let need_eh = ((exp_h * s).round() as u32).max(16);
        if vm.expanded || (morph > 0.06 && self.expanded_cache.is_some()) {
            if vm.expanded
                && (self.expanded_dirty
                    || self.expanded_cache.as_ref().is_none_or(|c| {
                        (c.dpi - s).abs() > 0.01 || c.w != need_ew || c.h != need_eh
                    }))
            {
                self.rebuild_expanded_cache(vm, s, cx, cy);
            }
        }

        let px0 = cx * s;
        let py0 = cy * s;
        let px1 = (cx + cw) * s;
        let py1 = (cy + ch) * s;
        let rad = radius * s;
        let mini = vm.is_mini_compact();
        let notch = vm.config.notch_mode || cy < 1.5;
        // Balanced Apple MacBook hardware ear curvature (10pt compact -> 15pt expanded)
        let ear_r = if notch {
            if mini { 5.5 * s } else { (10.0 + morph * 5.0) * s }
        } else {
            0.0
        };

        let sh_pad_x = if mini { (8.0 * s).ceil() as i32 } else { (26.0 * s).ceil() as i32 } + ear_r.ceil() as i32;
        let sh_pad_top = if notch { 0 } else { (10.0 * s).ceil() as i32 };
        let sh_pad_bot = if mini { (5.0 * s).ceil() as i32 } else { (30.0 * s).ceil() as i32 };
        let cur_x0 = ((px0.floor() as i32) - sh_pad_x).clamp(0, fb_w as i32);
        let cur_y0 = ((py0.floor() as i32) - sh_pad_top).clamp(0, fb_h as i32);
        let cur_x1 = ((px1.ceil() as i32) + sh_pad_x).clamp(0, fb_w as i32);
        let cur_y1 = ((py1.ceil() as i32) + sh_pad_bot).clamp(0, fb_h as i32);

        let (clr_x0, clr_y0, clr_x1, clr_y1) = match self.prev_dirty_px {
            Some((ox0, oy0, ox1, oy1)) => (
                ox0.min(cur_x0).clamp(0, fb_w as i32),
                oy0.min(cur_y0).clamp(0, fb_h as i32),
                ox1.max(cur_x1).clamp(0, fb_w as i32),
                oy1.max(cur_y1).clamp(0, fb_h as i32),
            ),
            None => (0, 0, fb_w as i32, fb_h as i32),
        };
        let stride = fb_w as usize * 4;
        if clr_x0 < clr_x1 && clr_y0 < clr_y1 {
            for y in clr_y0..clr_y1 {
                let row = y as usize * stride;
                let a = row + clr_x0 as usize * 4;
                let b = (row + clr_x1 as usize * 4).min(dst_bgra.len());
                if a < b {
                    dst_bgra[a..b].fill(0);
                }
            }
        }
        self.prev_dirty_px = Some((cur_x0, cur_y0, cur_x1, cur_y1));

        let half_w = (px1 - px0) * 0.5;
        let half_h = (py1 - py0) * 0.5;
        let mid_x = (px0 + px1) * 0.5;
        let mid_y = (py0 + py1) * 0.5;
        let theme_spec = IslandTheme::from_name(
            &vm.config.glass_theme,
            vm.ambient_accent_cur,
            vm.ambient_mix_cur,
            vm.eq_phase,
            vm.hovered_capsule || vm.expanded,
        );
        let body_px = [theme_spec.base_b, theme_spec.base_g, theme_spec.base_r, 255u8];
        let sh_oy = if mini { 1.0 * s } else if notch { 2.5 * s } else { 6.5 * s };
        let sigma = if mini { 1.9 * s } else { 8.5 * s };
        let sigma3 = sigma * 3.0;
        let inv_sigma3_lut = 256.0 / sigma3;
        let gauss_lut = shadow_gauss_lut();
        let max_sh_a: f32 = if morph > 0.2 { 44.0 } else if mini { 18.0 } else { 34.0 };
        let sh_min_a: f32 = if mini { 3.5 } else { 2.0 };

        let fast_y0 = (py0 + if notch { 2.0 } else { rad + 2.0 }).ceil() as i32;
        let fast_y1 = (py1 - rad - 2.0).floor() as i32;
        let fast_x0 = (px0 + 2.5).ceil() as i32;
        let fast_x1 = (px1 - 2.5).floor() as i32;

        let inner_x0 = (px0 + rad + 2.0).ceil() as i32;
        let inner_x1 = (px1 - rad - 2.0).floor() as i32;
        let inner_y0 = (py0 + 2.5).ceil() as i32;
        let inner_y1 = (py1 - 2.5).floor() as i32;
        let inv_caps_w = 1.0 / (px1 - px0).max(1.0);
        let inv_caps_h = 1.0 / (py1 - py0).max(1.0);
        let inv_border_px = 1.0 / (16.0 * s).max(1.0);

        for y in cur_y0..cur_y1 {
            let py = y as f32 + 0.5;
            let row = y as usize * stride;
            let y_norm = ((py - py0) * inv_caps_h).clamp(0.0, 1.0);

            let (span_l, span_r) = if y >= fast_y0 && y < fast_y1 && fast_x0 < fast_x1 {
                (fast_x0.max(cur_x0), fast_x1.min(cur_x1))
            } else if y >= inner_y0 && y < inner_y1 && inner_x0 < inner_x1 {
                (inner_x0.max(cur_x0), inner_x1.min(cur_x1))
            } else {
                (cur_x1, cur_x1)
            };

            if span_l < span_r {
                let a = row + span_l as usize * 4;
                let b = (row + span_r as usize * 4).min(dst_bgra.len());
                if a < b {
                    let slice = &mut dst_bgra[a..b];
                    if theme_spec.kind == ThemeKind::Obsidian {
                        for px in slice.chunks_exact_mut(4) {
                            px.copy_from_slice(&body_px);
                        }
                    } else {
                        // Sample 2px blocks inside the flat interior for smooth zero-banding gradients at 144 Hz
                        let dy_top = (py - py0).max(0.0);
                        let dy_bot = (py1 - py).max(0.0);
                        let notch_fill_fade = if notch {
                            (dy_top / (14.0 * s)).clamp(0.0, 1.0)
                        } else {
                            1.0
                        };
                        let mut x_px = span_l;
                        for chunk in slice.chunks_mut(8) {
                            let fx = x_px as f32 + 1.0;
                            let x_norm = ((fx - px0) * inv_caps_w).clamp(0.0, 1.0);
                            let edge_d = (fx - px0).min(px1 - fx).min(dy_top).min(dy_bot).max(0.0);
                            let edge_t = (1.0 - edge_d * inv_border_px).clamp(0.0, 1.0);
                            let (cr0, cg0, cb0) = theme_spec.sample_fill(x_norm, y_norm, edge_t);
                            let cr = (cr0 as f32 * notch_fill_fade) as u8;
                            let cg = (cg0 as f32 * notch_fill_fade) as u8;
                            let cb = (cb0 as f32 * notch_fill_fade) as u8;
                            let gpx = [cb, cg, cr, 255u8];
                            for px in chunk.chunks_exact_mut(4) {
                                px.copy_from_slice(&gpx);
                            }
                            x_px += 2;
                        }
                    }
                }
            }

            let notch_fill_fade = if notch {
                ((py - py0) / (14.0 * s)).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let notch_rim_fade = if notch {
                ((py - py0 - 2.0 * s) / (10.0 * s)).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let notch_sh_fade = if notch {
                ((py - py0 - ear_r * 0.75) / (12.0 * s)).clamp(0.0, 1.0)
            } else {
                (py / (4.5 * s)).clamp(0.0, 1.0)
            };

            let mut eval_x = |x: i32| {
                let px = x as f32 + 0.5;
                let d = sd_capsule(px, py, mid_x, mid_y, py0, half_w, half_h, rad, ear_r, notch);
                let di = row + x as usize * 4;
                if d <= -1.6 {
                    if theme_spec.kind == ThemeKind::Obsidian {
                        dst_bgra[di] = body_px[0];
                        dst_bgra[di + 1] = body_px[1];
                        dst_bgra[di + 2] = body_px[2];
                        dst_bgra[di + 3] = 255;
                    } else {
                        let x_norm = ((px - px0) * inv_caps_w).clamp(0.0, 1.0);
                        let edge_t = (1.0 - (-d) * inv_border_px).clamp(0.0, 1.0);
                        let (cr, cg, cb) = theme_spec.sample_fill(x_norm, y_norm, edge_t);
                        dst_bgra[di] = (cb as f32 * notch_fill_fade) as u8;
                        dst_bgra[di + 1] = (cg as f32 * notch_fill_fade) as u8;
                        dst_bgra[di + 2] = (cr as f32 * notch_fill_fade) as u8;
                        dst_bgra[di + 3] = 255;
                    }
                    return;
                }
                if d < 0.75 {
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    let x_norm = ((px - px0) * inv_caps_w).clamp(0.0, 1.0);
                    let (br, bg, bb) = if theme_spec.kind == ThemeKind::Obsidian {
                        (0.0f32, 0.0f32, 0.0f32)
                    } else {
                        let (r0, g0, b0) = theme_spec.sample_fill(x_norm, y_norm, 1.0);
                        (r0 as f32 * notch_fill_fade, g0 as f32 * notch_fill_fade, b0 as f32 * notch_fill_fade)
                    };
                    let (rr, rg, rb, rim_a_raw) = theme_spec.sample_rim(x_norm, y_norm, d, s);
                    let rk = rim_a_raw * notch_rim_fade * cov;
                    let b = ((bb * cov) + rb * rk).min(255.0) as u8;
                    let g = ((bg * cov) + rg * rk).min(255.0) as u8;
                    let r = ((br * cov) + rr * rk).min(255.0) as u8;
                    let a_body = 255.0 * cov;
                    if cov >= 0.995 {
                        dst_bgra[di] = b;
                        dst_bgra[di + 1] = g;
                        dst_bgra[di + 2] = r;
                        dst_bgra[di + 3] = 255;
                    } else {
                        // Never cast shadow from concave ears (pass ear_r = 0.0) so top corners stay razor-clean
                        let d_sh = sd_capsule(px, py - sh_oy, mid_x, mid_y, py0, half_w, half_h, rad, 0.0, notch);
                        let sh_a = (if d_sh <= 0.0 {
                            max_sh_a
                        } else if d_sh < sigma3 {
                            let idx = ((d_sh * inv_sigma3_lut) as usize).min(256);
                            max_sh_a * gauss_lut[idx]
                        } else {
                            0.0
                        }) * notch_sh_fade;
                        let inv = 1.0 - cov;
                        let out_a = (a_body + sh_a * inv).min(255.0);
                        dst_bgra[di] = b.min(out_a as u8);
                        dst_bgra[di + 1] = g.min(out_a as u8);
                        dst_bgra[di + 2] = r.min(out_a as u8);
                        dst_bgra[di + 3] = out_a as u8;
                    }
                    return;
                }
                let d_sh = sd_capsule(px, py - sh_oy, mid_x, mid_y, py0, half_w, half_h, rad, 0.0, notch);
                if d_sh < sigma3 {
                    let sh_a = (if d_sh <= 0.0 {
                        max_sh_a
                    } else {
                        let idx = ((d_sh * inv_sigma3_lut) as usize).min(256);
                        max_sh_a * gauss_lut[idx]
                    }) * notch_sh_fade;
                    if sh_a >= sh_min_a {
                        dst_bgra[di + 3] = sh_a as u8;
                    }
                }
            };

            if span_l < span_r {
                for x in cur_x0..span_l {
                    eval_x(x);
                }
                for x in span_r..cur_x1 {
                    eval_x(x);
                }
            } else {
                for x in cur_x0..cur_x1 {
                    eval_x(x);
                }
            }
        }

        if show_toast {
            let t_prog = ((ch - IDLE_H) / (ov_h - IDLE_H).max(1.0)).clamp(0.0, 1.0);
            let ta = smoothstep(0.18, 0.78, t_prog);
            if ta > 0.02 {
                if let Some(ref layer) = self.toast_cache {
                    let opt_scale = 0.88 + 0.12 * smoothstep(0.0, 1.0, t_prog);
                    composite_layer_clipped(
                        dst_bgra, fb_w, fb_h, layer, mid_x, mid_y, px0, py0, px1, py1, rad, notch,
                        opt_scale, ta,
                    );
                }
                if t_prog > 0.85 {
                    for h in &self.toast_hits {
                        hits.push(HitTarget { x: h.x + cx, y: h.y + cy, w: h.w, h: h.h, action: h.action.clone() });
                    }
                }
            }
        } else {
            if morph < 0.42 {
                let ca = smoothstep(0.34, 0.0, morph);
                if ca > 0.02 {
                    if let Some(ref layer) = self.compact_cache {
                        let c_scale = 1.0 + 0.08 * smoothstep(0.0, 0.38, morph);
                        composite_layer_clipped(
                            dst_bgra, fb_w, fb_h, layer, mid_x, mid_y, px0, py0, px1, py1, rad, notch,
                            c_scale, ca,
                        );
                    }
                }
            }
            if morph > 0.08 {
                let t_clamped = vm.tab_anim.clamp(0.0, 1.0);
                let tab_ease = 1.0 - (1.0 - t_clamped).powi(3);
                // Keep 42% minimum visibility during tab switch so nav bar & content glide smoothly with zero blank blink
                let tab_alpha = 0.42 + 0.58 * tab_ease;
                let ea = smoothstep(0.10, 0.60, morph) * tab_alpha;
                if ea > 0.02 {
                    if let Some(ref layer) = self.expanded_cache {
                        let settled_1to1 = vm.expanded
                            && vm.tab_anim >= 0.999
                            && morph >= 0.996
                            && (cw - exp_w).abs() < 0.35
                            && (ch - exp_h).abs() < 0.35;
                        let e_scale = if settled_1to1 {
                            1.0
                        } else {
                            let morph_scale = 0.88 + 0.12 * smoothstep(0.0, 0.96, morph);
                            morph_scale * (0.976 + 0.024 * tab_ease)
                        };
                        composite_layer_clipped(
                            dst_bgra, fb_w, fb_h, layer, mid_x, mid_y, px0, py0, px1, py1, rad, notch,
                            e_scale, ea,
                        );
                    }
                }
                if vm.expanded && morph > 0.55 {
                    for h in &self.expanded_hits {
                        hits.push(HitTarget { x: h.x + cx, y: h.y + cy, w: h.w, h: h.h, action: h.action.clone() });
                    }
                }
            }
        }

        (log_w, log_h)
    }

    fn rebuild_compact_cache(&mut self, vm: &IslandViewModel, s: f32, lw: f32, lh: f32) {
        let pw = ((lw * s).round() as u32).max(16);
        let ph = ((lh * s).round() as u32).max(8);
        let mut pm = match self.compact_cache.take() {
            Some(mut prev) if prev.w == pw && prev.h == ph => {
                prev.bgra.fill(0);
                IntSize::from_wh(pw, ph)
                    .and_then(|sz| Pixmap::from_vec(prev.bgra, sz))
                    .unwrap_or_else(|| Pixmap::new(pw, ph).expect("compact pixmap"))
            }
            _ => Pixmap::new(pw, ph).expect("compact pixmap"),
        };
        if vm.has_compact_activity() {
            self.draw_active_pill(&mut pm, s, vm, 0.0, 0.0, lw, lh);
        } else {
            self.draw_idle_pill(&mut pm, s, vm, 0.0, 0.0, lw, lh);
        }
        self.compact_cache = Some(rgba_pixmap_to_bgra(pm, s));
        self.compact_dirty = false;
    }

    fn rebuild_expanded_cache(&mut self, vm: &IslandViewModel, s: f32, cx: f32, cy: f32) {
        let (ew, eh, _) = vm.expanded_size();
        let pw = ((ew * s).round() as u32).max(16);
        let ph = ((eh * s).round() as u32).max(16);
        let mut pm = Pixmap::new(pw, ph).expect("expanded pixmap");
        self.local_hover = vm.hover_pos.map(|(mx, my)| (mx - cx, my - cy));
        let mut hits = std::mem::take(&mut self.expanded_hits);
        hits.clear();
        self.draw_expanded(&mut pm, s, vm, 0.0, 0.0, ew, eh, 1.0, &mut hits);
        self.expanded_hits = hits;
        self.expanded_cache = Some(rgba_pixmap_to_bgra(pm, s));
        self.expanded_dirty = false;
    }

    fn rebuild_toast_cache(&mut self, vm: &IslandViewModel, s: f32, cx: f32, cy: f32) {
        if !vm.has_overlay() {
            self.toast_cache = None;
            self.toast_hits.clear();
            self.toast_dirty = false;
            return;
        }
        let (ow, oh, _) = vm.overlay_size();
        let pw = ((ow * s).round() as u32).max(16);
        let ph = ((oh * s).round() as u32).max(16);
        let mut pm = Pixmap::new(pw, ph).expect("overlay pixmap");
        self.local_hover = vm.hover_pos.map(|(mx, my)| (mx - cx, my - cy));
        let mut hits = std::mem::take(&mut self.toast_hits);
        hits.clear();
        if let Some(step) = vm.tour_step {
            self.draw_tour_overlay(&mut pm, s, vm, step, 0.0, 0.0, ow, oh, &mut hits);
        } else if let Some(ref upd) = vm.update_banner {
            self.draw_update_banner(&mut pm, s, vm, upd, 0.0, 0.0, ow, oh, &mut hits);
        } else if let Some(ref toast) = vm.toast {
            self.draw_toast(&mut pm, s, vm, toast, 0.0, 0.0, ow, oh, &mut hits);
        }
        self.toast_hits = hits;
        self.toast_cache = Some(rgba_pixmap_to_bgra(pm, s));
        self.toast_dirty = false;
    }

    pub fn render(
        &mut self,
        vm: &IslandViewModel,
        dpi_scale: f32,
        hits: &mut Vec<HitTarget>,
    ) -> (&Pixmap, f32, f32) {
        self.invalidate_all();
        self.reset_dirty_rect();
        let (log_w, log_h) = Self::canvas_size(vm, CanvasMode::Compact);
        let px_w = ((log_w * dpi_scale).round() as u32).max(16);
        let px_h = ((log_h * dpi_scale).round() as u32).max(16);
        let mut bgra = vec![0u8; (px_w * px_h * 4) as usize];
        self.compose_apple_frame_bgra(vm, dpi_scale, CanvasMode::Compact, &mut bgra, px_w, px_h, hits);
        let mut pm = Pixmap::new(px_w, px_h).expect("preview pixmap");
        for (d, s_px) in pm.data_mut().chunks_exact_mut(4).zip(bgra.chunks_exact(4)) {
            d[0] = s_px[2];
            d[1] = s_px[1];
            d[2] = s_px[0];
            d[3] = s_px[3];
        }
        self.pixmap = Some(pm);
        (self.pixmap.as_ref().unwrap(), log_w, log_h)
    }

    fn draw_idle_pill(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        if h <= 16.0 || !vm.config.show_clock_idle {
            let bar_w = if h <= 16.0 { 22.0 } else { 28.0 };
            let bar_h = if h <= 16.0 { 2.4 } else { 3.0 };
            let bar_col = if vm.hovered_capsule {
                (255, 255, 255, 224)
            } else {
                (255, 255, 255, 108)
            };
            self.fill_rounded(
                pm,
                s,
                x + (w - bar_w) * 0.5,
                y + (h - bar_h) * 0.5,
                bar_w,
                bar_h,
                bar_h * 0.5,
                bar_col,
            );
            return;
        }
        let mark_alpha = if vm.hovered_capsule { 0.96 } else { 0.78 };
        let mw = 18.0;
        let mh = 18.0;
        self.blit_rgba(
            pm,
            s,
            &self.mark_rgba.2.clone(),
            self.mark_rgba.0,
            self.mark_rgba.1,
            x + 12.0,
            y + (h - mh) * 0.5,
            mw,
            mh,
            mark_alpha,
            0.0,
        );

        let clk_col = if vm.hovered_capsule {
            C_PURE_WHITE
        } else {
            (255, 255, 255, 228)
        };
        self.draw_text_tracked(
            pm,
            s,
            &vm.clock_text,
            x + 36.0,
            y + h * 0.5,
            w - 49.0,
            12.4,
            FontWeight::LyricSoft,
            -0.015,
            clk_col,
            Align::Right,
        );
    }

    fn draw_hud_pill(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        hud: &HudKind,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        let cy = y + h * 0.5;
        let en = vm.config.is_en();
        match hud {
            HudKind::Volume { pct, muted } => {
                let icon = if *muted || *pct == 0 {
                    "vol_mute"
                } else if *pct < 50 {
                    "vol_low"
                } else {
                    "vol_high"
                };
                let ic_col = if *muted || *pct == 0 { C_RED } else { C_PURE_WHITE };
                self.draw_icon(pm, s, icon, x + 21.0, cy, 13.5, ic_col);

                let bar_x = x + 38.0;
                let bar_w = (w - 84.0).max(4.0);
                let bar_h = 5.5;
                self.fill_rounded(pm, s, bar_x, cy - bar_h * 0.5, bar_w, bar_h, bar_h * 0.5, (255, 255, 255, 48));
                let fill_w = if *muted { 0.0 } else { (bar_w * (*pct as f32 / 100.0)).clamp(0.0, bar_w) };
                if fill_w >= 2.0 {
                    self.fill_rounded(pm, s, bar_x, cy - bar_h * 0.5, fill_w, bar_h, bar_h * 0.5, C_PURE_WHITE);
                }
                let lbl = if *muted {
                    if en { "Mute".into() } else { "Bisu".into() }
                } else {
                    format!("{pct}%")
                };
                self.draw_text_tracked(pm, s, &lbl, x + w - 42.0, cy, 32.0, 11.5, FontWeight::Medium, 0.0, C_WHITE, Align::Right);
            }
            HudKind::Brightness { pct } => {
                self.draw_icon(pm, s, "sun", x + 21.0, cy, 14.0, C_PURE_WHITE);
                let bar_x = x + 38.0;
                let bar_w = (w - 84.0).max(4.0);
                let bar_h = 5.5;
                self.fill_rounded(pm, s, bar_x, cy - bar_h * 0.5, bar_w, bar_h, bar_h * 0.5, (255, 255, 255, 48));
                let fill_w = (bar_w * (*pct as f32 / 100.0)).clamp(0.0, bar_w);
                if fill_w >= 2.0 {
                    self.fill_rounded(pm, s, bar_x, cy - bar_h * 0.5, fill_w, bar_h, bar_h * 0.5, (255, 246, 214, 255));
                }
                let lbl = format!("{pct}%");
                self.draw_text_tracked(pm, s, &lbl, x + w - 42.0, cy, 32.0, 11.5, FontWeight::Medium, 0.0, C_WHITE, Align::Right);
            }
            HudKind::Charger { pct, charging } => {
                let accent = if *pct <= 20 && !*charging {
                    C_RED
                } else {
                    C_PURE_WHITE
                };
                if *charging {
                    self.draw_icon(pm, s, "bolt", x + 20.0, cy, 13.5, C_PURE_WHITE);
                } else {
                    self.fill_circle(pm, s, x + 20.0, cy, 3.6, accent);
                }
                let status = if *charging && *pct >= 99 {
                    if en { "Charged" } else { "Baterai Penuh" }
                } else if *charging {
                    if en { "Charging" } else { "Mengisi Daya" }
                } else if en {
                    "On Battery"
                } else {
                    "Mode Baterai"
                };
                self.draw_text_tracked(pm, s, status, x + 34.0, cy, (w - 114.0).max(24.0), 12.2, FontWeight::Medium, -0.01, C_PURE_WHITE, Align::Left);

                let pct_txt = format!("{pct}%");
                self.draw_text_tracked(pm, s, &pct_txt, x + w - 78.0, cy, 38.0, 12.0, FontWeight::Bold, 0.0, accent, Align::Right);
                let bx = x + w - 34.0;
                let by = cy - 6.0;
                let bw = 22.0;
                let bh = 12.0;
                self.stroke_rounded(pm, s, bx, by, bw, bh, 3.2, (255, 255, 255, 128), 1.1);
                self.fill_rounded(pm, s, bx + bw + 1.2, cy - 2.2, 2.0, 4.4, 1.0, (255, 255, 255, 128));
                let inner_max = (bw - 4.0).max(2.0);
                let inner_w = (inner_max * (*pct as f32 / 100.0)).clamp(2.0, inner_max);
                self.fill_rounded(pm, s, bx + 2.0, by + 2.0, inner_w, bh - 4.0, 1.8, accent);
            }
            HudKind::AudioDevice {
                name,
                battery_pct,
                is_bluetooth,
            } => {
                let ic_col = if *is_bluetooth { C_BLUE } else { C_PURE_WHITE };
                self.fill_circle(
                    pm,
                    s,
                    x + 20.0,
                    cy,
                    10.5,
                    if *is_bluetooth { (10, 132, 255, 36) } else { C_SURFACE },
                );
                self.draw_icon(
                    pm,
                    s,
                    if *is_bluetooth { "headphones" } else { "vol_high" },
                    x + 20.0,
                    cy,
                    12.0,
                    ic_col,
                );
                let right_w = if battery_pct.is_some() { 54.0 } else { 58.0 };
                self.draw_text_tracked(
                    pm,
                    s,
                    name,
                    x + 37.0,
                    cy,
                    (w - 44.0 - right_w).max(60.0),
                    12.2,
                    FontWeight::Medium,
                    -0.01,
                    C_PURE_WHITE,
                    Align::Left,
                );
                if let Some(pct) = battery_pct {
                    let b_col = if *pct <= 20 { C_RED } else { (48, 209, 88, 255) };
                    let txt = format!("{pct}%");
                    self.draw_text_tracked(
                        pm,
                        s,
                        &txt,
                        x + w - 54.0,
                        cy,
                        42.0,
                        11.6,
                        FontWeight::Bold,
                        0.0,
                        b_col,
                        Align::Right,
                    );
                } else {
                    let tag = if *is_bluetooth {
                        "BT"
                    } else if en {
                        "Audio"
                    } else {
                        "Suara"
                    };
                    self.draw_text_tracked(
                        pm,
                        s,
                        tag,
                        x + w - 58.0,
                        cy,
                        46.0,
                        11.0,
                        FontWeight::Medium,
                        0.0,
                        C_SECONDARY,
                        Align::Right,
                    );
                }
            }
        }
    }

    fn draw_active_pill(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        if let Some(ref hud) = vm.hud {
            self.draw_hud_pill(pm, s, vm, hud, x, y, w, h);
            return;
        }
        let cy = y + h * 0.5;
        let mini = h <= 16.0;
        let en = vm.config.is_en();
        match &vm.voice_state {
            VoiceUiState::Recording { elapsed_sec, level } => {
                let pulse = 0.72 + 0.28 * (vm.eq_phase * 1.4).sin().abs();
                self.fill_circle(pm, s, x + 18.0, cy, 4.2, (255, 69, 58, (255.0 * pulse) as u8));
                let secs = *elapsed_sec as u32;
                let timer_s = format!("{}:{:02}", secs / 60, secs % 60);
                self.draw_text_tracked(
                    pm,
                    s,
                    &timer_s,
                    x + 28.0,
                    cy,
                    38.0,
                    11.8,
                    FontWeight::Bold,
                    0.0,
                    C_PURE_WHITE,
                    Align::Left,
                );
                let lvl = level.clamp(0.05, 1.0);
                let bars = 9usize;
                let pitch = 5.2;
                let start_x = x + (w - (bars as f32 - 1.0) * pitch) * 0.5 + 4.0;
                for i in 0..bars {
                    let dist = ((i as f32) - (bars as f32 - 1.0) * 0.5).abs() / (bars as f32 * 0.5);
                    let env = (1.0 - dist * 0.55).max(0.35);
                    let wave = 0.35 + 0.65 * (vm.eq_phase * 2.2 + i as f32 * 0.95).sin().abs();
                    let bh = (3.5 + 16.5 * lvl * env * wave).clamp(3.0, 20.0);
                    self.fill_rounded(
                        pm,
                        s,
                        start_x + i as f32 * pitch,
                        cy - bh * 0.5,
                        2.6,
                        bh,
                        1.3,
                        (255, 118, 108, 245),
                    );
                }
                let stop_lbl = if en { "Stop" } else { "Selesai" };
                self.draw_text_tracked(
                    pm,
                    s,
                    stop_lbl,
                    x + w - 62.0,
                    cy,
                    50.0,
                    11.2,
                    FontWeight::Medium,
                    0.0,
                    C_SECONDARY,
                    Align::Right,
                );
                return;
            }
            VoiceUiState::Transcribing => {
                self.draw_icon(pm, s, "spark", x + 20.0, cy, 12.5, C_BLUE);
                let txt = if en { "Local AI writing…" } else { "AI Lokal mengetik…" };
                self.draw_text_tracked(
                    pm,
                    s,
                    txt,
                    x + 36.0,
                    cy,
                    w - 54.0,
                    12.2,
                    FontWeight::Medium,
                    -0.01,
                    C_PURE_WHITE,
                    Align::Center,
                );
                return;
            }
            VoiceUiState::Installing { pct, .. } => {
                self.stroke_circle(pm, s, x + 19.0, cy, 8.2, (255, 255, 255, 42), 2.1);
                self.draw_arc(pm, s, x + 19.0, cy, 8.2, -90.0, 360.0 * (*pct as f32 / 100.0), C_BLUE, 2.1);
                let txt = if en { "Installing Local AI" } else { "Memasang AI Lokal" };
                self.draw_text_tracked(pm, s, txt, x + 36.0, cy, w - 84.0, 12.0, FontWeight::Medium, -0.01, C_PURE_WHITE, Align::Left);
                let pct_s = format!("{pct}%");
                self.draw_text_tracked(pm, s, &pct_s, x + w - 46.0, cy, 34.0, 11.4, FontWeight::Bold, 0.0, C_BLUE, Align::Right);
                return;
            }
            VoiceUiState::Idle | VoiceUiState::Error(_) => {}
        }
        if let Some(ref act) = vm.agent_activity {
            if mini {
                self.fill_circle(pm, s, x + 11.5, cy, 2.6, C_BLUE);
                let bar_w = 18.0;
                let bar_h = 2.2;
                let bar_col = if vm.hovered_capsule { (255, 255, 255, 220) } else { (255, 255, 255, 92) };
                self.fill_rounded(pm, s, x + (w - bar_w) * 0.5, cy - bar_h * 0.5, bar_w, bar_h, bar_h * 0.5, bar_col);
                self.draw_icon(pm, s, "spark", x + w - 13.0, cy, 7.8, C_BLUE);
            } else {
                if let Some(pct) = act.progress {
                    self.stroke_circle(pm, s, x + 19.0, cy, 8.2, (255, 255, 255, 42), 2.1);
                    self.draw_arc(pm, s, x + 19.0, cy, 8.2, -90.0, 360.0 * (pct as f32 / 100.0), C_BLUE, 2.1);
                    self.draw_text_tracked(pm, s, &act.title, x + 36.0, cy, w - 84.0, 12.2, FontWeight::Medium, -0.01, C_PURE_WHITE, Align::Left);
                    let pct_s = format!("{pct}%");
                    self.draw_text_tracked(pm, s, &pct_s, x + w - 46.0, cy, 34.0, 11.5, FontWeight::Bold, 0.0, C_BLUE, Align::Right);
                } else {
                    self.draw_icon(pm, s, "spark", x + 19.0, cy, 12.5, C_BLUE);
                    self.draw_text_tracked(pm, s, &act.title, x + 34.0, cy, w - 64.0, 12.2, FontWeight::Medium, -0.01, C_PURE_WHITE, Align::Center);
                    self.fill_circle(pm, s, x + w - 16.0, cy, 3.4, C_BLUE);
                }
            }
        } else if vm.config.show_downloads_pill && !vm.downloads.is_empty() {
            let dl = &vm.downloads[0];
            let clean_name = dl
                .name
                .trim_end_matches(".crdownload")
                .trim_end_matches(".part");
            if mini {
                self.fill_circle(pm, s, x + 11.5, cy, 2.6, C_BLUE);
                let bar_w = 18.0;
                let bar_h = 2.2;
                let bar_col = if vm.hovered_capsule { (255, 255, 255, 220) } else { (255, 255, 255, 92) };
                self.fill_rounded(pm, s, x + (w - bar_w) * 0.5, cy - bar_h * 0.5, bar_w, bar_h, bar_h * 0.5, bar_col);
                self.draw_icon(pm, s, "save", x + w - 13.0, cy, 7.6, C_PURE_WHITE);
            } else {
                self.fill_circle(pm, s, x + 19.0, cy, 9.5, (10, 132, 255, 34));
                self.draw_icon(pm, s, "save", x + 19.0, cy, 10.5, C_BLUE);
                let stat = if dl.speed_bps > 0 {
                    format!("{}/s", format_bytes(dl.speed_bps))
                } else {
                    format_bytes(dl.bytes)
                };
                self.draw_text_tracked(pm, s, clean_name, x + 36.0, cy, w - 118.0, 12.0, FontWeight::Medium, -0.01, C_PURE_WHITE, Align::Left);
                self.draw_text_tracked(pm, s, &stat, x + w - 80.0, cy, 66.0, 11.2, FontWeight::Medium, 0.0, C_BLUE, Align::Right);
            }
        } else if vm.media.available && (vm.media.playing || !vm.media.title.is_empty()) {
            let accent = vm.current_raw_accent();
            if mini {
                let dot_cx = x + 11.5;
                if let Some((aw, ah, ref data)) = vm.album_rgba {
                    self.blit_rgba(pm, s, data, aw, ah, dot_cx - 3.5, cy - 3.5, 7.0, 7.0, 1.0, 3.5);
                } else {
                    self.fill_circle(pm, s, dot_cx, cy, 2.8, (accent.0, accent.1, accent.2, 255));
                }
                let bar_w = 18.0;
                let bar_h = 2.2;
                let bar_col = if vm.hovered_capsule { (255, 255, 255, 220) } else { (255, 255, 255, 86) };
                self.fill_rounded(pm, s, x + (w - bar_w) * 0.5, cy - bar_h * 0.5, bar_w, bar_h, bar_h * 0.5, bar_col);
                self.draw_micro_waveform(pm, s, x + w - 21.0, cy, vm.eq_phase, vm.media.playing, accent);
            } else {
                let art_sz = 24.0;
                let art_pad = (h - art_sz) * 0.5;
                let art_r = 8.5;
                let tr_t = vm.track_anim.clamp(0.0, 1.0);
                let tr_ease = 1.0 - (1.0 - tr_t).powi(3);
                if tr_ease < 0.995 {
                    if let Some((pw, ph, ref pdata)) = vm.prev_album_rgba {
                        self.blit_rgba(pm, s, pdata, pw, ph, x + art_pad, y + art_pad, art_sz, art_sz, 1.0 - tr_ease, art_r);
                    }
                }
                if let Some((aw, ah, ref data)) = vm.album_rgba {
                    self.blit_rgba(pm, s, data, aw, ah, x + art_pad, y + art_pad, art_sz, art_sz, tr_ease, art_r);
                    self.stroke_rounded(pm, s, x + art_pad + 0.4, y + art_pad + 0.4, art_sz - 0.8, art_sz - 0.8, art_r - 0.4, (255, 255, 255, 28), 0.7);
                } else if vm.prev_album_rgba.is_none() {
                    self.fill_rounded(pm, s, x + art_pad, y + art_pad, art_sz, art_sz, art_r, C_SURFACE);
                    self.draw_icon(pm, s, "music", x + art_pad + art_sz * 0.5, cy, 11.0, C_WHITE);
                }

                let text_inset = art_pad + art_sz + 8.0;
                let text_w = (w - text_inset - 38.0).max(20.0);

                if vm.media.playing {
                    let clip_y0 = y + 2.5;
                    let clip_y1 = y + h - 2.5;
                    let fade_y = 6.0;
                    if let Some((wait_prog, rem_s)) = vm.lyric_wait_info() {
                        if rem_s <= 5.0 {
                            self.draw_lyric_breathing_dots(
                                pm,
                                s,
                                x + w * 0.5,
                                cy,
                                2.4,
                                8.5,
                                wait_prog,
                                rem_s,
                                vm.eq_phase,
                                accent,
                                Align::Center,
                            );
                        } else {
                            let tr_dy = (1.0 - tr_ease) * 4.5;
                            let title_a = (70.0 + 185.0 * tr_ease).clamp(0.0, 255.0) as u8;
                            self.draw_text_tracked(
                                pm,
                                s,
                                &vm.media.title,
                                x + text_inset,
                                cy + tr_dy,
                                text_w,
                                12.8,
                                FontWeight::LyricSoft,
                                -0.015,
                                (255, 255, 255, title_a),
                                Align::Center,
                            );
                        }
                    } else if let Some((l_idx, lyric_txt, prog)) = vm.current_lyric_info() {
                        let scroll = vm.lyric_scroll;
                        let settle = (1.0 - scroll.abs()).clamp(0.0, 1.0);
                        let tr_line = if vm.config.lyrics_translate {
                            vm.lyric_translations
                                .get(l_idx)
                                .map(|s| s.trim())
                                .filter(|s| !s.is_empty())
                        } else {
                            None
                        };
                        let main_cy = if tr_line.is_some() { cy - 6.5 } else { cy };
                        if scroll.abs() > 0.01 && !vm.lyric_prev_text.is_empty() && !is_instrumental_lyric(&vm.lyric_prev_text) {
                            let prev_a = ((1.0 - settle) * 165.0).clamp(0.0, 255.0) as u8;
                            if prev_a > 4 {
                                let prev_y = main_cy - 15.0 * (1.0 - scroll);
                                self.draw_lyric_line_masked(
                                    pm,
                                    s,
                                    &vm.lyric_prev_text,
                                    x + text_inset,
                                    prev_y,
                                    text_w,
                                    if tr_line.is_some() { 11.8 } else { 12.8 },
                                    FontWeight::LyricSoft,
                                    -0.015,
                                    (255, 255, 255, prev_a),
                                    Align::Center,
                                    clip_y0,
                                    clip_y1,
                                    fade_y,
                                );
                            }
                        }
                        let in_y = main_cy + 15.0 * scroll;
                        let bright_a = (165.0 + 90.0 * settle).clamp(0.0, 255.0) as u8;
                        let dim_a = (62.0 + 40.0 * settle).clamp(0.0, 255.0) as u8;
                        let line_float = if vm.config.lyric_karaoke {
                            1.0
                        } else {
                            0.65 + 0.35 * (vm.eq_phase * 0.55).sin()
                        };
                        let smooth_prog = if vm.config.lyric_karaoke && vm.media.playing {
                            vm.lyric_karaoke_cur
                        } else {
                            prog
                        };
                        self.draw_lyric_sing_line(
                            pm,
                            s,
                            lyric_txt,
                            x + text_inset,
                            in_y,
                            text_w,
                            if tr_line.is_some() { 12.0 } else { 13.0 },
                            FontWeight::Bold,
                            -0.015,
                            (255, 255, 255, bright_a),
                            (255, 255, 255, dim_a),
                            accent,
                            smooth_prog,
                            line_float,
                            Align::Center,
                            clip_y0,
                            clip_y1,
                            fade_y,
                        );
                        if let Some(tr) = tr_line {
                            let tr_a = (145.0 * settle).clamp(0.0, 220.0) as u8;
                            if tr_a > 8 {
                                self.draw_lyric_line_masked(
                                    pm,
                                    s,
                                    tr,
                                    x + text_inset,
                                    cy + 9.2 + 8.0 * scroll,
                                    text_w,
                                    10.0,
                                    FontWeight::Regular,
                                    -0.005,
                                    (178, 214, 255, tr_a),
                                    Align::Center,
                                    clip_y0,
                                    clip_y1,
                                    fade_y,
                                );
                            }
                        }
                    } else {
                        self.draw_text_tracked(
                            pm,
                            s,
                            &vm.media.title,
                            x + text_inset,
                            cy,
                            text_w,
                            12.8,
                            FontWeight::LyricSoft,
                            -0.015,
                            C_PURE_WHITE,
                            Align::Center,
                        );
                    }
                } else {
                    self.draw_text_tracked(
                        pm,
                        s,
                        &vm.media.title,
                        x + text_inset,
                        cy,
                        text_w,
                        12.8,
                        FontWeight::LyricSoft,
                        -0.015,
                        C_PURE_WHITE,
                        Align::Center,
                    );
                }

                self.draw_waveform(pm, s, x + w - 31.0, cy, vm.eq_phase, vm.media.playing, accent);
            }
        } else if vm.timer_running {
            let total = if vm.timer_is_break {
                300
            } else {
                vm.config.focus_minutes.max(1) * 60
            };
            let frac = (vm.timer_seconds as f32 / total as f32).clamp(0.0, 1.0);
            if mini {
                let dot_col = if vm.timer_is_break { C_ORANGE } else { C_PURE_WHITE };
                self.fill_circle(pm, s, x + 12.0, cy, 2.4, dot_col);
                let digits = format!("{:02}:{:02}", vm.timer_seconds / 60, vm.timer_seconds % 60);
                self.draw_text_tracked(pm, s, &digits, x + 20.0, cy, w - 30.0, 9.2, FontWeight::Bold, 0.0, C_PURE_WHITE, Align::Right);
            } else {
                self.stroke_circle(pm, s, x + 19.0, cy, 8.5, (255, 255, 255, 42), 2.2);
                self.draw_arc(pm, s, x + 19.0, cy, 8.5, -90.0, 360.0 * frac, C_PURE_WHITE, 2.2);

                let label = format!(
                    "{} · {:02}:{:02}",
                    if vm.timer_is_break {
                        if vm.config.is_en() { "Break" } else { "Jeda" }
                    } else if vm.config.is_en() {
                        "Focus"
                    } else {
                        "Fokus"
                    },
                    vm.timer_seconds / 60,
                    vm.timer_seconds % 60
                );
                self.draw_text_tracked(pm, s, &label, x + 36.0, cy, w - 56.0, 12.5, FontWeight::Medium, -0.012, C_PURE_WHITE, Align::Center);
            }
        } else if vm.pairing_key.is_some() {
            if mini {
                self.fill_circle(pm, s, x + 11.5, cy, 2.4, C_PURE_WHITE);
                let bar_w = 16.0;
                let bar_h = 2.2;
                let bar_col = if vm.hovered_capsule { (255, 255, 255, 220) } else { (255, 255, 255, 92) };
                self.fill_rounded(pm, s, x + (w - bar_w) * 0.5, cy - bar_h * 0.5, bar_w, bar_h, bar_h * 0.5, bar_col);
                self.draw_icon(pm, s, "transfer", x + w - 13.0, cy, 7.6, C_PURE_WHITE);
            } else {
                self.draw_icon(pm, s, "transfer", x + 20.0, cy, 12.0, C_PURE_WHITE);
                let txt = if vm.config.is_en() {
                    "Phone Transfer Active"
                } else {
                    "Sesi Transfer Aktif"
                };
                self.draw_text_tracked(pm, s, txt, x + 34.0, cy, w - 52.0, 12.5, FontWeight::Medium, -0.012, C_PURE_WHITE, Align::Center);
            }
        } else if vm.has_privacy_active() {
            let is_cam = vm.privacy.cam_in_use;
            let dot_col = if is_cam { (48, 209, 88, 255) } else { C_ORANGE };
            if mini {
                self.fill_circle(pm, s, x + 11.5, cy, 2.6, dot_col);
                let lbl = if is_cam { "Cam" } else { "Mic" };
                self.draw_text_tracked(pm, s, lbl, x + 20.0, cy, w - 30.0, 9.0, FontWeight::Medium, 0.0, C_PURE_WHITE, Align::Right);
            } else {
                self.fill_circle(pm, s, x + 18.0, cy, 3.8, dot_col);
                let app_name = if is_cam {
                    vm.privacy.cam_app.as_deref()
                } else {
                    vm.privacy.mic_app.as_deref()
                };
                let label = match (is_cam, app_name, en) {
                    (true, Some(a), true) => format!("Camera · {a}"),
                    (true, Some(a), false) => format!("Kamera · {a}"),
                    (true, None, true) => "Camera Active".into(),
                    (true, None, false) => "Kamera Aktif".into(),
                    (false, Some(a), _) => format!("Mic · {a}"),
                    (false, None, true) => "Mic Active".into(),
                    (false, None, false) => "Mic Aktif".into(),
                };
                self.draw_text_tracked(pm, s, &label, x + 30.0, cy, w - 46.0, 12.2, FontWeight::Medium, -0.012, C_PURE_WHITE, Align::Center);
            }
        } else if vm.mic_muted == Some(true) {
            if mini {
                self.fill_circle(pm, s, x + 11.5, cy, 2.5, C_RED);
                self.draw_text_tracked(pm, s, "Mic", x + 20.0, cy, w - 30.0, 9.0, FontWeight::Medium, 0.0, C_PURE_WHITE, Align::Right);
            } else {
                self.fill_circle(pm, s, x + 18.0, cy, 3.8, C_RED);
                let txt = if vm.config.is_en() { "Microphone Muted" } else { "Mikrofon Dibisukan" };
                self.draw_text_tracked(pm, s, txt, x + 30.0, cy, w - 50.0, 12.5, FontWeight::Medium, -0.012, C_PURE_WHITE, Align::Center);
            }
        } else if vm.config.show_sys_pill {
            if mini {
                let bar_w = 22.0;
                let bar_h = 2.4;
                let bar_col = if vm.hovered_capsule { (255, 255, 255, 224) } else { (255, 255, 255, 118) };
                self.fill_rounded(pm, s, x + (w - bar_w) * 0.5, y + (h - bar_h) * 0.5, bar_w, bar_h, bar_h * 0.5, bar_col);
            } else if vm.config.show_clock_idle {
                let short_clk = vm.clock_text.split('·').next_back().unwrap_or(&vm.clock_text).trim();
                let txt = format!("{short_clk}  ·  CPU {}%  ·  RAM {}%", vm.sys.cpu_pct, vm.sys.ram_pct);
                self.draw_text_tracked(pm, s, &txt, x + 12.0, cy, w - 24.0, 11.6, FontWeight::Medium, -0.008, C_PURE_WHITE, Align::Center);
            } else {
                let txt = format!("CPU {}%  ·  RAM {}%", vm.sys.cpu_pct, vm.sys.ram_pct);
                self.draw_text_tracked(pm, s, &txt, x + 14.0, cy, w - 28.0, 11.8, FontWeight::Medium, 0.0, C_PURE_WHITE, Align::Center);
            }
        }
    }

    fn draw_mark(&self, pm: &mut Pixmap, s: f32, x: f32, y: f32, size: f32) {
        self.blit_rgba(
            pm,
            s,
            &self.mark_rgba.2,
            self.mark_rgba.0,
            self.mark_rgba.1,
            x,
            y,
            size,
            size,
            0.96,
            0.0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tour_overlay(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        step: u8,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        hits: &mut Vec<HitTarget>,
    ) {
        let en = vm.config.is_en();
        if step == 0 {
            self.fill_circle(pm, s, x + 38.0, y + 38.0, 18.0, C_SURFACE);
            self.draw_mark(pm, s, x + 27.0, y + 27.0, 22.0);

            let is_update = vm.config.onboarded;
            let title = if is_update {
                if en {
                    format!("What's New in v{APP_VERSION}")
                } else {
                    format!("Apa yang Baru di v{APP_VERSION}!")
                }
            } else if en {
                format!("Welcome to Luna Land v{APP_VERSION}")
            } else {
                format!("Selamat datang di Luna Land v{APP_VERSION}")
            };
            let sub = if is_update {
                if en {
                    "Quick 20-second guide to your new AI, Themes & Convert tools?"
                } else {
                    "Lihat panduan singkat fitur baru AI, Tema, & Convert?"
                }
            } else if en {
                "Take a quick 30-second tour, or jump right in?"
            } else {
                "Mau lihat panduan singkat, atau langsung pakai?"
            };
            self.draw_text_tracked(
                pm,
                s,
                &title,
                x + 66.0,
                y + 28.0,
                w - 86.0,
                13.8,
                FontWeight::Bold,
                -0.015,
                C_PURE_WHITE,
                Align::Left,
            );
            self.draw_text_tracked(
                pm,
                s,
                sub,
                x + 66.0,
                y + 49.0,
                w - 86.0,
                11.8,
                FontWeight::Regular,
                0.0,
                C_SECONDARY,
                Align::Left,
            );

            self.fill_rect(pm, s, x + 20.0, y + 72.0, w - 40.0, 1.0, C_HAIRLINE);

            let ver = format!("v{APP_VERSION} · 100% Free");
            self.draw_text_tracked(
                pm,
                s,
                &ver,
                x + 22.0,
                y + 98.0,
                140.0,
                11.2,
                FontWeight::Medium,
                0.0,
                C_MUTED,
                Align::Left,
            );

            let start_w = if is_update {
                if en { 116.0 } else { 126.0 }
            } else if en {
                104.0
            } else {
                116.0
            };
            let skip_w = if en { 68.0 } else { 76.0 };
            let btn_y = y + 84.0;
            let start_x = x + w - 20.0 - start_w;
            let skip_x = start_x - 8.0 - skip_w;

            self.draw_pill_btn(
                pm,
                s,
                vm,
                skip_x,
                btn_y,
                skip_w,
                28.0,
                if en { "Skip" } else { "Lewati" },
                false,
                false,
                Action::TourSkip,
                hits,
            );
            self.draw_pill_btn(
                pm,
                s,
                vm,
                start_x,
                btn_y,
                start_w,
                28.0,
                if is_update {
                    if en { "See New Features" } else { "Lihat Fitur Baru" }
                } else if en {
                    "Start Tour"
                } else {
                    "Ikut Panduan"
                },
                true,
                false,
                Action::TourNext,
                hits,
            );
            return;
        }

        let clamped = step.clamp(1, 4);
        let (icon, title, line1, line2) = match (clamped, en) {
            (1, false) => (
                "sparkle",
                "4 Tema Baru + Flush Notch",
                "Tema Ambient otomatis berubah warna halus ngikutin cover lagu.",
                "Ganti ke Obsidian, Midnight, Aurora, atau Flush Notch di Pengaturan.",
            ),
            (1, true) => (
                "sparkle",
                "4 New Themes + Flush Notch",
                "Ambient theme smoothly shifts color to match your album cover.",
                "Switch between Obsidian, Midnight, Aurora, & Flush Notch in Settings.",
            ),
            (2, false) => (
                "sparkle",
                "AI Chatbot (BYOK) · Alt+Shift+A",
                "Chat AI langsung di Island pakai API key sendiri (Gemini/Groq gratis).",
                "Ada tombol 1 klik Ringkas, Terjemahin, & Jelasin isi Clipboard.",
            ),
            (2, true) => (
                "sparkle",
                "AI Chatbot (BYOK) · Alt+Shift+A",
                "Multi-turn AI chat in the Island with your own key (free Gemini/Groq).",
                "Includes 1-click Summarize, Translate, & Explain for your Clipboard.",
            ),
            (3, false) => (
                "controls",
                "Convert File Offline & Scrubber Musik",
                "Kompres JPG, Gabung PDF, sampai PDF ke Word di Controls -> File.",
                "Bar durasi lagu sekarang bisa diklik/digeser + riwayat 200 Clipboard.",
            ),
            (3, true) => (
                "controls",
                "Offline File Convert & Music Scrubber",
                "Compress JPG, Merge PDF, & PDF to Word inside Controls -> File.",
                "Drag the music progress bar to seek + 200-item Clipboard history.",
            ),
            (_, false) => (
                "heart",
                "Dukung Luna Land Tetap 100% Gratis!",
                "Suka dengan update v0.5.0? Bantu kasih Star di GitHub biar makin ramai.",
                "Atau traktir kopi biar developer makin semangat rilis fitur baru!",
            ),
            (_, true) => (
                "heart",
                "Keep Luna Land 100% Free & Open-Source!",
                "Enjoying v0.5.0? Drop a Star on GitHub so more people discover it.",
                "Or buy the developer a coffee to fuel the next big update!",
            ),
        };

        self.fill_circle(pm, s, x + 36.0, y + 30.0, 15.0, C_SURFACE);
        self.draw_icon(pm, s, icon, x + 36.0, y + 30.0, 13.0, C_PURE_WHITE);
        self.draw_text_tracked(
            pm,
            s,
            title,
            x + 60.0,
            y + 30.0,
            w - 120.0,
            13.6,
            FontWeight::Bold,
            -0.015,
            C_PURE_WHITE,
            Align::Left,
        );
        let step_lbl = format!("{clamped} / 4");
        self.draw_text_tracked(
            pm,
            s,
            &step_lbl,
            x + w - 66.0,
            y + 30.0,
            46.0,
            11.4,
            FontWeight::Medium,
            0.0,
            C_MUTED,
            Align::Right,
        );

        self.draw_text_tracked(
            pm,
            s,
            line1,
            x + 22.0,
            y + 59.0,
            w - 44.0,
            11.8,
            FontWeight::Regular,
            0.0,
            (255, 255, 255, 222),
            Align::Left,
        );
        self.draw_text_tracked(
            pm,
            s,
            line2,
            x + 22.0,
            y + 77.0,
            w - 44.0,
            11.8,
            FontWeight::Regular,
            0.0,
            C_SECONDARY,
            Align::Left,
        );

        self.fill_rect(pm, s, x + 20.0, y + 96.0, w - 40.0, 1.0, C_HAIRLINE);

        let btn_y = y + 106.0;
        for i in 1..=4u8 {
            let dot_x = x + 26.0 + (i - 1) as f32 * 11.0;
            let dot_col = if i == clamped {
                C_PURE_WHITE
            } else {
                (255, 255, 255, 58)
            };
            self.fill_circle(pm, s, dot_x, btn_y + 14.0, if i == clamped { 3.2 } else { 2.4 }, dot_col);
        }

        if clamped < 4 {
            let next_w = if en { 76.0 } else { 82.0 };
            let next_x = x + w - 20.0 - next_w;
            self.draw_pill_btn(
                pm,
                s,
                vm,
                next_x,
                btn_y,
                next_w,
                28.0,
                if en { "Next" } else { "Lanjut" },
                true,
                false,
                Action::TourNext,
                hits,
            );
            let mut right_edge = next_x - 8.0;
            if clamped > 1 {
                let prev_w = if en { 66.0 } else { 78.0 };
                let prev_x = right_edge - prev_w;
                self.draw_pill_btn(
                    pm,
                    s,
                    vm,
                    prev_x,
                    btn_y,
                    prev_w,
                    28.0,
                    if en { "Back" } else { "Kembali" },
                    false,
                    false,
                    Action::TourPrev,
                    hits,
                );
                right_edge = prev_x - 8.0;
            }
            let skip_w = if en { 58.0 } else { 68.0 };
            let skip_x = right_edge - skip_w;
            self.draw_pill_btn(
                pm,
                s,
                vm,
                skip_x,
                btn_y,
                skip_w,
                28.0,
                if en { "Skip" } else { "Lewati" },
                false,
                false,
                Action::TourSkip,
                hits,
            );
        } else {
            // Final step: prominent GitHub Star + Trakteer CTA buttons + Done
            let fy = y + h - 42.0;
            let gap = 8.0;
            let star_w = 118.0;
            let sup_w = 122.0;
            let done_w = 104.0;
            let star_x = x + 20.0;
            let sup_x = star_x + star_w + gap;
            let done_x = x + w - 20.0 - done_w;

            // Gold-accented Star on GitHub button
            let s_hov = hit_check(self.local_hover, star_x, fy, star_w, 30.0);
            self.fill_rounded(
                pm, s, star_x, fy, star_w, 30.0, 15.0,
                if s_hov { (255, 214, 10, 62) } else { (255, 214, 10, 42) },
            );
            self.stroke_rounded(pm, s, star_x + 0.5, fy + 0.5, star_w - 1.0, 29.0, 14.5, (255, 214, 10, 120), 0.8);
            self.draw_text_tracked(
                pm, s, if en { "★ Star GitHub" } else { "★ Star GitHub" },
                star_x, fy + 15.0, star_w, 11.8, FontWeight::Bold, -0.01, (255, 232, 128, 255), Align::Center,
            );
            hits.push(HitTarget { x: star_x, y: fy, w: star_w, h: 30.0, action: Action::OpenGithub });

            // Warm coral/orange Trakteer button
            let t_hov = hit_check(self.local_hover, sup_x, fy, sup_w, 30.0);
            self.fill_rounded(
                pm, s, sup_x, fy, sup_w, 30.0, 15.0,
                if t_hov { (255, 118, 64, 245) } else { (245, 96, 48, 235) },
            );
            self.draw_text_tracked(
                pm, s, if en { "Support / Tip" } else { "Trakteer Kopi" },
                sup_x, fy + 15.0, sup_w, 11.8, FontWeight::Bold, -0.01, C_PURE_WHITE, Align::Center,
            );
            hits.push(HitTarget { x: sup_x, y: fy, w: sup_w, h: 30.0, action: Action::OpenSupport });

            self.draw_pill_btn(
                pm,
                s,
                vm,
                done_x,
                fy,
                done_w,
                30.0,
                if en { "Get Started" } else { "Mulai Pakai" },
                true,
                false,
                Action::TourFinish,
                hits,
            );
        }
        let _ = h;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_update_banner(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        upd: &UpdateBannerState,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        hits: &mut Vec<HitTarget>,
    ) {
        let en = vm.config.is_en();
        self.fill_circle(pm, s, x + 38.0, y + 36.0, 18.0, C_SURFACE);
        self.draw_mark(pm, s, x + 27.0, y + 25.0, 22.0);
        self.fill_circle(pm, s, x + 51.0, y + 23.0, 4.2, C_BLUE);

        if let Some(pct) = upd.downloading {
            let title = if en {
                format!("Updating to v{}… {}%", upd.version, pct)
            } else {
                format!("Mengunduh v{}… {}%", upd.version, pct)
            };
            self.draw_text_tracked(
                pm,
                s,
                &title,
                x + 66.0,
                y + 28.0,
                w - 86.0,
                13.4,
                FontWeight::Bold,
                -0.015,
                C_PURE_WHITE,
                Align::Left,
            );
            let bar_x = x + 66.0;
            let bar_y = y + 48.0;
            let bar_w = w - 88.0;
            self.fill_rounded(pm, s, bar_x, bar_y, bar_w, 5.5, 2.75, C_SURFACE);
            let fill_w = (bar_w * (pct as f32 / 100.0)).max(8.0);
            self.fill_rounded(pm, s, bar_x, bar_y, fill_w, 5.5, 2.75, C_BLUE);

            let note = if en {
                "Luna Land will relaunch automatically once installed."
            } else {
                "Luna Land akan restart otomatis setelah selesai."
            };
            self.draw_text_tracked(
                pm,
                s,
                note,
                x + 22.0,
                y + 84.0,
                w - 44.0,
                11.4,
                FontWeight::Regular,
                0.0,
                C_SECONDARY,
                Align::Left,
            );
            let _ = h;
            return;
        }

        let title = if en {
            format!("Update Available  v{}", upd.version)
        } else {
            format!("Update Tersedia  v{}", upd.version)
        };
        let sub = if !upd.notes.trim().is_empty() {
            upd.notes.trim().to_string()
        } else if en {
            format!("Ready to install (v{} -> v{})", upd.current_version, upd.version)
        } else {
            format!("Siap dipasang (v{} -> v{})", upd.current_version, upd.version)
        };
        let ver_sub = if en {
            format!("v{} -> v{}", upd.current_version, upd.version)
        } else {
            format!("Saat ini v{} -> v{}", upd.current_version, upd.version)
        };
        self.draw_text_tracked(
            pm,
            s,
            &title,
            x + 66.0,
            y + 23.0,
            w - 86.0,
            13.6,
            FontWeight::Bold,
            -0.015,
            C_PURE_WHITE,
            Align::Left,
        );
        self.draw_text_tracked(
            pm,
            s,
            &ver_sub,
            x + 66.0,
            y + 41.0,
            w - 86.0,
            11.0,
            FontWeight::Medium,
            0.0,
            (130, 192, 255, 230),
            Align::Left,
        );
        self.draw_text_tracked(
            pm,
            s,
            &sub,
            x + 66.0,
            y + 58.0,
            w - 86.0,
            11.2,
            FontWeight::Regular,
            0.0,
            C_SECONDARY,
            Align::Left,
        );

        self.fill_rect(pm, s, x + 20.0, y + 76.0, w - 40.0, 1.0, C_HAIRLINE);

        let btn_y = y + 86.0;
        let act_btn = if upd.can_install {
            Action::InstallUpdate
        } else {
            Action::OpenReleasePage
        };
        let upd_lbl = if upd.can_install {
            if en { "Update Now" } else { "Update Sekarang" }
        } else if en {
            "Open Release"
        } else {
            "Buka Rilis"
        };
        let upd_w = if en { 112.0 } else { 128.0 };
        let snooze_w = if en { 86.0 } else { 88.0 };
        let skip_w = if en { 56.0 } else { 62.0 };
        let upd_x = x + w - 20.0 - upd_w;
        let snooze_x = upd_x - 8.0 - snooze_w;

        let skip_hov = hit_check(self.local_hover, x + 20.0, btn_y, skip_w, 27.0);
        if skip_hov {
            self.fill_rounded(pm, s, x + 20.0, btn_y, skip_w, 27.0, 13.5, C_SURFACE_HOVER);
        }
        self.draw_text_tracked(
            pm,
            s,
            if en { "Skip" } else { "Lewati" },
            x + 20.0,
            btn_y + 13.5,
            skip_w,
            11.4,
            FontWeight::Medium,
            0.0,
            if skip_hov { C_PURE_WHITE } else { C_MUTED },
            Align::Center,
        );
        hits.push(HitTarget {
            x: x + 20.0,
            y: btn_y,
            w: skip_w,
            h: 27.0,
            action: Action::DismissUpdateBanner,
        });

        self.draw_pill_btn(
            pm,
            s,
            vm,
            snooze_x,
            btn_y,
            snooze_w,
            27.0,
            if en { "Later (24h)" } else { "Nanti (24j)" },
            false,
            false,
            Action::SnoozeUpdateBanner,
            hits,
        );
        self.draw_pill_btn(
            pm,
            s,
            vm,
            upd_x,
            btn_y,
            upd_w,
            27.0,
            upd_lbl,
            true,
            false,
            act_btn,
            hits,
        );
        let _ = h;
    }

    fn draw_toast(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        toast: &ToastState,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        hits: &mut Vec<HitTarget>,
    ) {
        let cy = y + h * 0.5;
        self.fill_circle(pm, s, x + 30.0, cy, 17.0, C_SURFACE);
        self.draw_text_tracked(pm, s, &toast.badge, x + 14.0, cy, 32.0, 13.5, FontWeight::Bold, 0.0, C_PURE_WHITE, Align::Center);

        self.draw_text_tracked(pm, s, &toast.sender, x + 56.0, y + 26.0, w - 140.0, 13.0, FontWeight::Bold, -0.015, C_PURE_WHITE, Align::Left);
        let now_txt = if vm.config.is_en() { "now" } else { "baru saja" };
        self.draw_text_tracked(pm, s, now_txt, x + w - 98.0, y + 26.0, 54.0, 11.0, FontWeight::Regular, 0.0, C_MUTED, Align::Right);

        self.draw_ghost_icon_btn(pm, s, x + w - 34.0, y + 14.0, 22.0, "close", 8.5, false, Some(C_SECONDARY), Action::DismissToast, hits);
        self.draw_text_tracked(pm, s, &toast.body, x + 56.0, y + 52.0, w - 102.0, 12.2, FontWeight::Regular, 0.0, (255, 255, 255, 210), Align::Left);
        self.draw_ghost_icon_btn(pm, s, x + w - 34.0, y + h - 34.0, 24.0, "copy", 10.5, false, Some(C_SECONDARY), Action::CopyToast, hits);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_expanded(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        _alpha: f32,
        hits: &mut Vec<HitTarget>,
    ) {
        if vm.active_tab == Tab::Music {
            self.draw_music_tab(pm, s, vm, x, y, w, h, hits);
        } else {
            let pad = 20.0;
            let ix = x + pad;
            let iy = y + 12.0;
            let iw = w - pad * 2.0;

            let mut tx = ix;
            for tab in Tab::ALL {
                let selected = vm.active_tab == tab;
                let icon = match tab {
                    Tab::Music => "music",
                    Tab::Notifications => "bell",
                    Tab::Transfer => "transfer",
                    Tab::Focus => "focus",
                    Tab::Capture => "capture",
                    Tab::Controls => "controls",
                    Tab::Ai => "sparkle",
                    Tab::Settings => "settings",
                };
                self.draw_ghost_icon_btn(
                    pm,
                    s,
                    tx,
                    iy,
                    24.0,
                    icon,
                    12.0,
                    selected,
                    Some((255, 255, 255, 112)),
                    Action::SelectTab(tab),
                    hits,
                );
                if tab == Tab::Notifications && vm.unread_notifications > 0 {
                    self.fill_circle(pm, s, tx + 18.5, iy + 5.5, 2.8, C_BLUE);
                }
                tx += 28.0;
            }

            let mut rx = ix + iw;
            rx -= 24.0;
            self.draw_ghost_icon_btn(pm, s, rx, iy, 24.0, "up", 10.5, false, Some((255, 255, 255, 112)), Action::Collapse, hits);
            rx -= 26.0;
            self.draw_ghost_icon_btn(pm, s, rx, iy, 24.0, "pin", 11.0, vm.pinned, Some((255, 255, 255, 96)), Action::TogglePin, hits);
            rx -= 26.0;
            self.draw_ghost_icon_btn(pm, s, rx, iy, 24.0, "external", 11.0, false, Some((255, 255, 255, 96)), Action::OpenWebApp, hits);

            let stage_x = ix;
            let stage_y = iy + 30.0;
            let stage_w = iw;
            let stage_h = h - 12.0 - 30.0 - 16.0;

            match vm.active_tab {
                Tab::Notifications => self.draw_notifications_tab(pm, s, vm, stage_x, stage_y, stage_w, stage_h, hits),
                Tab::Transfer => self.draw_transfer_tab(pm, s, vm, stage_x, stage_y, stage_w, stage_h, hits),
                Tab::Focus => self.draw_focus_tab(pm, s, vm, stage_x, stage_y, stage_w, stage_h, hits),
                Tab::Capture => self.draw_capture_tab(pm, s, vm, stage_x, stage_y, stage_w, stage_h, hits),
                Tab::Controls => self.draw_controls_tab(pm, s, vm, stage_x, stage_y, stage_w, stage_h, hits),
                Tab::Ai => self.draw_ai_tab(pm, s, vm, stage_x, stage_y, stage_w, stage_h, hits),
                Tab::Settings => self.draw_settings_tab(pm, s, vm, stage_x, stage_y, stage_w, stage_h, hits),
                Tab::Music => {}
            }
        }

        if let Some(msg) = &vm.notice {
            let max_bw = (w - 36.0).max(160.0);
            let measured = self.measure_text_w(msg, 11.0 * s, FontWeight::Medium, 0.0) / s + 28.0;
            let bw = measured.clamp(160.0, max_bw);
            let bx = x + (w - bw) * 0.5;
            let by = y + h - 38.0;
            self.fill_rounded(pm, s, bx, by, bw, 26.0, 13.0, (28, 28, 32, 248));
            self.stroke_rounded(pm, s, bx + 0.5, by + 0.5, bw - 1.0, 25.0, 12.5, (255, 255, 255, 32), 0.9);
            self.draw_text_tracked(pm, s, msg, bx + 10.0, by + 13.0, bw - 20.0, 11.0, FontWeight::Medium, 0.0, C_PURE_WHITE, Align::Center);
        }
    }

    fn wrap_lines_island(
        &mut self,
        text: &str,
        max_w: f32,
        size: f32,
        weight: FontWeight,
        s: f32,
        max_lines: usize,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        let cleaned = text.replace("**", "").replace("__", "").replace('`', "");
        let max_px = max_w * s;
        for para in cleaned.lines() {
            let trimmed = para.trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut cur = String::new();
            for word in trimmed.split_whitespace() {
                let candidate = if cur.is_empty() {
                    word.to_string()
                } else {
                    format!("{cur} {word}")
                };
                if self.measure_text_w(&candidate, size * s, weight, 0.0) <= max_px {
                    cur = candidate;
                } else {
                    if !cur.is_empty() {
                        lines.push(cur);
                        if lines.len() >= max_lines {
                            return lines;
                        }
                    }
                    cur = word.to_string();
                }
            }
            if !cur.is_empty() {
                lines.push(cur);
                if lines.len() >= max_lines {
                    return lines;
                }
            }
        }
        lines
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_notifications_tab(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        hits: &mut Vec<HitTarget>,
    ) {
        let en = vm.config.is_en();
        let total = vm.notifications.len();
        let title = if en { "Notifications" } else { "Notifikasi" };
        self.draw_text_tracked(
            pm,
            s,
            title,
            x + 2.0,
            y + 13.0,
            160.0,
            14.2,
            FontWeight::Bold,
            -0.015,
            C_PURE_WHITE,
            Align::Left,
        );
        if total > 0 {
            let tw = self.measure_text_w(title, 14.2 * s, FontWeight::Bold, -0.015) / s;
            let bx = x + 10.0 + tw;
            let cnt = total.to_string();
            let bw = (cnt.len() as f32 * 7.5 + 14.0).max(22.0);
            self.fill_rounded(pm, s, bx, y + 4.0, bw, 18.0, 9.0, C_SURFACE);
            self.draw_text_tracked(pm, s, &cnt, bx, y + 13.0, bw, 10.6, FontWeight::Bold, 0.0, C_SECONDARY, Align::Center);
        }

        let pc_lbl = match (vm.config.mirror_pc_notifications, en) {
            (true, true) => "PC Apps: On",
            (false, true) => "PC Apps: Off",
            (true, false) => "App PC: Aktif",
            (false, false) => "App PC: Mati",
        };
        let clear_off = if !vm.notifications.is_empty() {
            if en { 70.0 } else { 84.0 }
        } else {
            0.0
        };
        self.draw_pill_btn(
            pm,
            s,
            vm,
            x + w - clear_off - 108.0,
            y + 1.0,
            108.0,
            24.0,
            pc_lbl,
            vm.config.mirror_pc_notifications,
            false,
            Action::ToggleMirrorPcNotifs,
            hits,
        );

        if !vm.notifications.is_empty() {
            let cw = if en { 64.0 } else { 78.0 };
            self.draw_pill_btn(
                pm,
                s,
                vm,
                x + w - cw,
                y + 1.0,
                cw,
                24.0,
                if en { "Clear" } else { "Bersihkan" },
                false,
                false,
                Action::ClearNotifications,
                hits,
            );
        }

        let list_y = y + 34.0;
        let list_h = h - 34.0;

        if vm.notifications.is_empty() {
            self.fill_rounded(pm, s, x, list_y + 8.0, w, list_h - 14.0, 18.0, C_SURFACE);
            let cx = x + w * 0.5;
            let cy = list_y + list_h * 0.40;
            self.fill_circle(pm, s, cx, cy, 20.0, (255, 255, 255, 16));
            self.draw_icon(pm, s, "bell", cx, cy, 16.0, C_SECONDARY);
            self.draw_text_tracked(
                pm,
                s,
                if en { "All caught up" } else { "Belum ada notifikasi baru" },
                x + 20.0,
                cy + 34.0,
                w - 40.0,
                13.2,
                FontWeight::Bold,
                -0.01,
                C_WHITE,
                Align::Center,
            );
            let sub_msg = if vm.pc_notif_access_denied && vm.config.mirror_pc_notifications {
                if en {
                    "Enable Windows notification access to mirror Discord, WhatsApp & PC apps."
                } else {
                    "Aktifkan izin notifikasi Windows agar Discord, WhatsApp & app PC muncul."
                }
            } else if en {
                "Discord, WhatsApp, PC apps, phone files & AI Agent alerts appear here."
            } else {
                "Notif Discord, WhatsApp, aplikasi PC, file HP & AI Agent tampil di sini."
            };
            self.draw_text_tracked(
                pm,
                s,
                sub_msg,
                x + 24.0,
                cy + 54.0,
                w - 48.0,
                11.1,
                FontWeight::Regular,
                0.0,
                C_MUTED,
                Align::Center,
            );
            if vm.pc_notif_access_denied && vm.config.mirror_pc_notifications {
                self.draw_pill_btn(
                    pm,
                    s,
                    vm,
                    cx - 78.0,
                    cy + 72.0,
                    156.0,
                    26.0,
                    if en { "Allow in Windows" } else { "Buka Izin Windows" },
                    true,
                    false,
                    Action::WinShortcut("notif_access"),
                    hits,
                );
            }
            return;
        }

        let mut cy = list_y - vm.scroll_y;
        let bottom = list_y + list_h;

        for item in &vm.notifications {
            let lines = self.wrap_lines_island(&item.body, w - 124.0, 11.4, FontWeight::Regular, s, 2);
            let ch = if lines.len() >= 2 { 68.0 } else { 54.0 };
            if cy >= list_y - 2.0 && cy + ch <= bottom + 2.0 {
                let hov = hit_check(self.local_hover, x, cy, w, ch);
                self.fill_rounded(pm, s, x, cy, w, ch, 14.0, if hov { C_SURFACE_HOVER } else { C_SURFACE });

                let badge_bg = if item.kind == "agent" || item.kind == "update" { (10, 132, 255, 36) } else { (255, 255, 255, 22) };
                let badge_fg = if item.kind == "agent" || item.kind == "update" { C_BLUE } else { C_PURE_WHITE };
                self.fill_circle(pm, s, x + 22.0, cy + ch * 0.5, 13.0, badge_bg);
                self.draw_text_tracked(pm, s, &item.badge, x + 9.0, cy + ch * 0.5, 26.0, 10.0, FontWeight::Bold, 0.0, badge_fg, Align::Center);

                self.draw_text_tracked(pm, s, &item.sender, x + 44.0, cy + 16.0, w - 168.0, 12.2, FontWeight::Bold, -0.01, C_PURE_WHITE, Align::Left);
                self.draw_text_tracked(pm, s, &item.time, x + w - 118.0, cy + 16.0, 44.0, 10.4, FontWeight::Regular, 0.0, C_MUTED, Align::Right);

                if let Some(l1) = lines.first() {
                    self.draw_text_tracked(pm, s, l1, x + 44.0, cy + 34.0, w - 124.0, 11.4, FontWeight::Regular, 0.0, C_SECONDARY, Align::Left);
                }
                if let Some(l2) = lines.get(1) {
                    self.draw_text_tracked(pm, s, l2, x + 44.0, cy + 50.0, w - 124.0, 11.4, FontWeight::Regular, 0.0, C_SECONDARY, Align::Left);
                }

                let act_w = if item.kind == "update" { 66.0 } else { 58.0 };
                let act_x = x + w - 10.0 - act_w;
                let act_y = cy + (ch - 24.0) * 0.5;
                if item.kind == "update" {
                    self.draw_pill_btn(pm, s, vm, act_x, act_y, act_w, 24.0, "Update", true, false, Action::InstallUpdate, hits);
                } else if item.kind == "transfer" {
                    self.draw_pill_btn(pm, s, vm, act_x, act_y, act_w, 24.0, if en { "Open" } else { "Buka" }, false, false, Action::SelectTab(Tab::Transfer), hits);
                } else {
                    self.draw_pill_btn(pm, s, vm, act_x, act_y, act_w, 24.0, if en { "Copy" } else { "Salin" }, false, false, Action::CopyText(item.copy_text.clone()), hits);
                }
            }
            cy += ch + 8.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_focus_tab(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        hits: &mut Vec<HitTarget>,
    ) {
        let en = vm.config.is_en();
        let total = if vm.timer_is_break {
            300
        } else {
            vm.config.focus_minutes.max(1) * 60
        };

        let dial_cx = x + 64.0;
        let dial_cy = y + h * 0.5 + 2.0;
        let outer_r = 58.0;
        for i in 0..60 {
            let angle = ((i as f32) * 6.0 - 90.0).to_radians();
            let major = i % 5 == 0;
            let inner_r = if major { 48.5 } else { 52.5 };
            let active = (i * total) < (vm.timer_seconds * 60);
            let col = if active {
                if vm.timer_is_break { C_ORANGE } else { C_PURE_WHITE }
            } else {
                (255, 255, 255, 34)
            };
            self.draw_line(
                pm,
                s,
                dial_cx + inner_r * angle.cos(),
                dial_cy + inner_r * angle.sin(),
                dial_cx + outer_r * angle.cos(),
                dial_cy + outer_r * angle.sin(),
                col,
                if major { 2.0 } else { 1.2 },
            );
        }
        let digits = format!("{:02}:{:02}", vm.timer_seconds / 60, vm.timer_seconds % 60);
        let d_size = if vm.timer_seconds >= 6000 { 22.0 } else { 26.0 };
        self.draw_text_tracked(pm, s, &digits, dial_cx - 46.0, dial_cy - 5.0, 92.0, d_size, FontWeight::Bold, 0.0, C_PURE_WHITE, Align::Center);
        let sub = if vm.timer_is_break {
            if en { "Break" } else { "Istirahat" }
        } else if vm.timer_running {
            if en { "Focusing" } else { "Fokus" }
        } else if vm.timer_seconds < total {
            if en { "Paused" } else { "Dijeda" }
        } else {
            "Pomodoro"
        };
        self.draw_text_tracked(pm, s, sub, dial_cx - 44.0, dial_cy + 16.0, 88.0, 10.5, FontWeight::Medium, 0.0, C_SECONDARY, Align::Center);

        let rx = x + 144.0;
        let rw = w - 144.0;
        let mut ry = y + 10.0;

        if vm.editing_custom_focus {
            self.draw_text_field(
                pm,
                s,
                vm,
                rx,
                ry,
                rw - 56.0,
                28.0,
                &vm.custom_focus_text,
                if en { "Min (1-180)" } else { "Menit" },
                TextFieldId::FocusCustom,
                Action::FocusCustomField,
                hits,
            );
            self.draw_pill_btn(pm, s, vm, rx + rw - 50.0, ry, 50.0, 28.0, "OK", true, false, Action::ApplyCustomFocus, hits);
        } else {
            let custom = ![15, 25, 50].contains(&vm.config.focus_minutes);
            let custom_lbl = if custom {
                format!("{}m", vm.config.focus_minutes)
            } else if en {
                "Custom".into()
            } else {
                "Lain".into()
            };
            let sel_idx = match vm.config.focus_minutes {
                15 => 0,
                25 => 1,
                50 => 2,
                _ => 3,
            };
            self.draw_segmented(
                pm,
                s,
                rx,
                ry,
                rw,
                28.0,
                &[
                    ("15m", Some(Action::SetFocusPreset(15))),
                    ("25m", Some(Action::SetFocusPreset(25))),
                    ("50m", Some(Action::SetFocusPreset(50))),
                    (&custom_lbl, Some(Action::FocusCustomField)),
                ],
                sel_idx,
                hits,
            );
        }

        ry += 40.0;
        let start_lbl = if vm.timer_running {
            if en { "Pause" } else { "Jeda" }
        } else if vm.timer_seconds < total || vm.timer_is_break {
            if en { "Resume" } else { "Lanjut" }
        } else if en {
            "Start Focus"
        } else {
            "Mulai Fokus"
        };
        self.draw_pill_btn(pm, s, vm, rx, ry, rw - 38.0, 34.0, start_lbl, true, false, Action::ToggleTimer, hits);
        self.draw_ghost_icon_btn(pm, s, rx + rw - 32.0, ry + 1.0, 32.0, "reset", 13.5, false, Some(C_WHITE), Action::ResetTimer, hits);

        ry += 48.0;
        self.fill_rect(pm, s, rx, ry, rw, 1.0, C_HAIRLINE);
        let row_cy = ry + 20.0;
        self.draw_text_tracked(
            pm,
            s,
            if en { "Auto 5m Break" } else { "Jeda Otomatis 5m" },
            rx,
            row_cy,
            rw - 44.0,
            12.0,
            FontWeight::Medium,
            0.0,
            C_WHITE,
            Align::Left,
        );
        self.draw_apple_switch(pm, s, rx + rw - 36.0, row_cy - 10.0, vm.config.auto_break, Action::ToggleAutoBreak, hits);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_transfer_tab(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        hits: &mut Vec<HitTarget>,
    ) {
        let en = vm.config.is_en();
        let paired = vm.pairing_key.is_some();
        let left_w = 136.0;

        if paired && vm.qr_side > 0 && !vm.qr_cells.is_empty() {
            let qr_box = 124.0;
            let qx = x + 2.0;
            let qy = y + 8.0;
            self.fill_rounded(pm, s, qx, qy, qr_box, qr_box, 16.0, C_PURE_WHITE);
            let quiet = 3usize;
            let total = vm.qr_side + quiet * 2;
            let cell = (qr_box - 10.0) / (total as f32);
            let ox = qx + 5.0;
            let oy = qy + 5.0;
            for r in 0..vm.qr_side {
                for c in 0..vm.qr_side {
                    if vm.qr_cells[r * vm.qr_side + c] {
                        self.fill_rect(
                            pm,
                            s,
                            ox + ((c + quiet) as f32) * cell,
                            oy + ((r + quiet) as f32) * cell,
                            cell.ceil(),
                            cell.ceil(),
                            (10, 10, 12, 255),
                        );
                    }
                }
            }
            let bottom_lbl = if vm.direct_ap.is_some() {
                if vm.direct_qr_step == 0 {
                    if en { "1/2 Wi-Fi QR ›" } else { "1/2 QR Wi-Fi ›" }.into()
                } else if en {
                    "2/2 Transfer QR ›".into()
                } else {
                    "2/2 QR Kirim ›".into()
                }
            } else {
                match &vm.selected_ip {
                    Some(ip) if vm.addresses.len() > 1 => format!("{ip} ›"),
                    Some(ip) => ip.clone(),
                    None => "Wi-Fi".into(),
                }
            };
            let bottom_act = if vm.direct_ap.is_some() {
                Action::ToggleDirectQrStep
            } else {
                Action::CycleIp
            };
            let ly = qy + qr_box + 8.0;
            let l_hov = hit_check(self.local_hover, qx, ly, qr_box, 22.0);
            if l_hov {
                self.fill_rounded(pm, s, qx + 4.0, ly, qr_box - 8.0, 22.0, 11.0, C_SURFACE);
            }
            self.draw_text_tracked(
                pm,
                s,
                &bottom_lbl,
                qx,
                ly + 11.0,
                qr_box,
                11.0,
                FontWeight::Medium,
                0.0,
                if vm.direct_ap.is_some() || l_hov { C_PURE_WHITE } else { C_SECONDARY },
                Align::Center,
            );
            hits.push(HitTarget { x: qx, y: ly, w: qr_box, h: 22.0, action: bottom_act });
        } else {
            let cx = x + left_w * 0.5 - 4.0;
            let cy = y + h * 0.5 - 24.0;
            self.fill_circle(pm, s, cx, cy, 24.0, C_SURFACE_SOFT);
            self.draw_icon(pm, s, "transfer", cx, cy, 18.0, C_PURE_WHITE);
            let sub = if vm.direct_starting {
                if en { "Starting AP…" } else { "Menyalakan…" }
            } else if en {
                "No router needed"
            } else {
                "Tanpa router"
            };
            self.draw_text_tracked(pm, s, sub, x, cy + 34.0, left_w - 8.0, 10.8, FontWeight::Regular, 0.0, C_SECONDARY, Align::Center);
            self.draw_pill_btn(
                pm,
                s,
                vm,
                x + 4.0,
                cy + 50.0,
                left_w - 16.0,
                28.0,
                if vm.direct_starting {
                    if en { "Starting…" } else { "Memulai…" }
                } else {
                    "Direct Offline"
                },
                true,
                false,
                Action::StartDirectOffline,
                hits,
            );
        }

        let rx = x + left_w + 8.0;
        let rw = w - left_w - 8.0;

        self.draw_segmented(
            pm,
            s,
            rx,
            y + 6.0,
            122.0,
            26.0,
            &[
                (if en { "Files" } else { "File" }, Some(Action::SetTransferSub(0))),
                (if en { "Notes" } else { "Pesan" }, Some(Action::SetTransferSub(1))),
            ],
            vm.transfer_sub as usize,
            hits,
        );
        if paired {
            self.draw_ghost_icon_btn(pm, s, rx + rw - 122.0, y + 6.0, 26.0, "link", 11.5, false, Some(C_SECONDARY), Action::CopyPairLink, hits);
        }
        let pair_lbl = if paired {
            if en { "Disconnect" } else { "Putuskan" }
        } else if en {
            "Connect"
        } else {
            "Sambung"
        };
        self.draw_pill_btn(pm, s, vm, rx + rw - 92.0, y + 6.0, 92.0, 26.0, pair_lbl, !paired, false, Action::TogglePair, hits);

        let direct_hint = vm.direct_ap.as_ref().map(|ap| {
            if vm.direct_qr_step == 0 {
                if en {
                    format!("1/2 Scan Wi-Fi QR ({}) -> Join, then click 1/2", ap.ssid)
                } else {
                    format!("1/2 Scan QR Wi-Fi ({}) -> Gabung, lalu klik 1/2", ap.ssid)
                }
            } else if en {
                format!("2/2 Scan Transfer QR ({})", ap.ip)
            } else {
                format!("2/2 Scan QR Kirim ({})", ap.ip)
            }
        });
        let status = if !vm.transfer_status.is_empty() {
            vm.transfer_status.as_str()
        } else if let Some(ref dh) = direct_hint {
            dh.as_str()
        } else if paired {
            if en {
                "Scan QR with iPhone or Android on same Wi-Fi."
            } else {
                "Pindai QR dari HP di Wi-Fi yang sama."
            }
        } else if en {
            "Use Direct Offline or Connect on same Wi-Fi."
        } else {
            "Pakai Direct Offline atau Sambung di Wi-Fi sama."
        };
        self.draw_text_tracked(pm, s, status, rx + 2.0, y + 43.0, rw - 4.0, 10.8, FontWeight::Regular, 0.0, C_SECONDARY, Align::Left);

        let list_y = y + 56.0;
        let list_h = h - 94.0;
        if vm.transfer_sub == 0 {
            if vm.files.is_empty() {
                let empty = if en {
                    "Drop files onto the Island or click + Save File."
                } else {
                    "Seret file ke Island atau klik + Simpan File."
                };
                self.draw_text_tracked(pm, s, empty, rx + 2.0, list_y + 24.0, rw - 4.0, 11.5, FontWeight::Regular, 0.0, C_MUTED, Align::Left);
            } else {
                let row_h = 38.0;
                let max_rows = (list_h / row_h).floor().max(1.0) as usize;
                let skip = (vm.scroll_y / row_h).max(0.0) as usize;
                for (i, f) in vm.files.iter().skip(skip).take(max_rows).enumerate() {
                    let ry = list_y + (i as f32) * row_h;
                    if i > 0 {
                        self.fill_rect(pm, s, rx + 2.0, ry, rw - 4.0, 1.0, C_HAIRLINE);
                    }
                    let has_send_slot = paired || f.shared;
                    let actions_w = if has_send_slot { 106.0 } else { 82.0 };
                    let open_w = (rw - actions_w).max(60.0);
                    let row_hov = hit_check(self.local_hover, rx, ry + 2.0, open_w, row_h - 4.0);
                    if row_hov {
                        self.fill_rounded(pm, s, rx - 2.0, ry + 2.0, open_w + 2.0, row_h - 4.0, 8.0, (255, 255, 255, 14));
                    }
                    let icon_kind = FileIconKind::from_filename(&f.name);
                    self.draw_file_type_icon(pm, s, rx + 13.0, ry + row_h * 0.5, 24.0, icon_kind, true);
                    let tx = rx + 30.0;
                    let tw = (open_w - 34.0).max(40.0);
                    self.draw_text_tracked(pm, s, &f.name, tx, ry + 12.0, tw, 12.0, FontWeight::Medium, 0.0, C_PURE_WHITE, Align::Left);
                    let tag = if f.shared {
                        if en { "Shared" } else { "Dibagikan" }
                    } else if f.incoming {
                        if en { "From Phone" } else { "Dari HP" }
                    } else if en {
                        "Saved"
                    } else {
                        "Tersimpan"
                    };
                    let meta = format!("{} · {tag}", format_bytes(f.bytes));
                    self.draw_text_tracked(pm, s, &meta, tx, ry + 27.0, tw, 10.4, FontWeight::Regular, 0.0, C_MUTED, Align::Left);
                    hits.push(HitTarget {
                        x: rx,
                        y: ry + 2.0,
                        w: open_w,
                        h: row_h - 4.0,
                        action: Action::OpenFile(f.id.clone(), f.name.clone()),
                    });

                    if paired && !f.shared {
                        self.draw_ghost_icon_btn(pm, s, rx + rw - 102.0, ry + 6.0, 24.0, "send", 11.0, false, Some(C_SECONDARY), Action::ShareFile(f.id.clone()), hits);
                    } else if f.shared {
                        self.draw_icon(pm, s, "check", rx + rw - 90.0, ry + 18.0, 10.5, C_PURE_WHITE);
                    }
                    self.draw_ghost_icon_btn(pm, s, rx + rw - 76.0, ry + 6.0, 24.0, "copy", 11.0, false, Some(C_SECONDARY), Action::CopyFile(f.id.clone(), f.name.clone()), hits);
                    self.draw_ghost_icon_btn(pm, s, rx + rw - 50.0, ry + 6.0, 24.0, "save", 11.0, false, Some(C_SECONDARY), Action::SaveFile(f.id.clone(), f.name.clone()), hits);
                    self.draw_ghost_icon_btn(pm, s, rx + rw - 24.0, ry + 6.0, 24.0, "trash", 11.0, false, Some(C_MUTED), Action::DeleteFile(f.id.clone(), f.name.clone()), hits);
                }
            }
            let by = y + h - 30.0;
            let hint = if en {
                "Drag out or click to open"
            } else {
                "Seret keluar atau klik buka"
            };
            self.draw_text_tracked(pm, s, hint, rx + 2.0, by + 14.0, rw - 178.0, 10.2, FontWeight::Regular, 0.0, C_MUTED, Align::Left);
            self.draw_pill_btn(
                pm,
                s,
                vm,
                rx + rw - 170.0,
                by,
                64.0,
                26.0,
                "AI MCP",
                false,
                false,
                Action::CopyMcpConfig,
                hits,
            );
            self.draw_pill_btn(
                pm,
                s,
                vm,
                rx + rw - 100.0,
                by,
                100.0,
                26.0,
                if en { "+ Save File" } else { "+ Simpan File" },
                false,
                false,
                Action::PickFiles,
                hits,
            );
        } else {
            if vm.notes.is_empty() {
                let empty = if en {
                    "Save quick notes or send text to your phone."
                } else {
                    "Simpan catatan cepat atau kirim teks ke HP."
                };
                self.draw_text_tracked(pm, s, empty, rx + 2.0, list_y + 22.0, rw - 4.0, 11.5, FontWeight::Regular, 0.0, C_MUTED, Align::Left);
            } else {
                let row_h = 30.0;
                let max_rows = (list_h / row_h).floor().max(1.0) as usize;
                for (i, n) in vm.notes.iter().take(max_rows).enumerate() {
                    let ry = list_y + (i as f32) * row_h;
                    if i > 0 {
                        self.fill_rect(pm, s, rx + 2.0, ry, rw - 4.0, 1.0, C_HAIRLINE);
                    }
                    let who = if n.incoming {
                        if en { "Phone" } else { "HP" }
                    } else {
                        "PC"
                    };
                    self.draw_text_tracked(pm, s, who, rx + 2.0, ry + 15.0, 38.0, 10.4, FontWeight::Medium, 0.0, C_SECONDARY, Align::Left);
                    self.draw_text_tracked(pm, s, &n.text, rx + 42.0, ry + 15.0, rw - 96.0, 11.8, FontWeight::Regular, 0.0, C_WHITE, Align::Left);
                    self.draw_ghost_icon_btn(pm, s, rx + rw - 50.0, ry + 3.0, 24.0, "copy", 11.0, false, Some(C_SECONDARY), Action::CopyText(n.text.clone()), hits);
                    self.draw_ghost_icon_btn(pm, s, rx + rw - 24.0, ry + 3.0, 24.0, "trash", 11.0, false, Some((255, 110, 100, 220)), Action::DeleteNote(n.id.clone()), hits);
                }
            }
            let by = y + h - 30.0;
            self.draw_text_field(
                pm,
                s,
                vm,
                rx,
                by,
                rw - 68.0,
                26.0,
                &vm.note_draft,
                if paired {
                    if en { "Message for phone…" } else { "Pesan untuk HP…" }
                } else if en {
                    "Write a quick note…"
                } else {
                    "Tulis catatan cepat…"
                },
                TextFieldId::TransferNote,
                Action::FocusNoteField,
                hits,
            );
            self.draw_pill_btn(
                pm,
                s,
                vm,
                rx + rw - 62.0,
                by,
                62.0,
                26.0,
                if paired {
                    if en { "Send" } else { "Kirim" }
                } else if en {
                    "Save"
                } else {
                    "Simpan"
                },
                true,
                false,
                Action::SendNote,
                hits,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_music_tab(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        hits: &mut Vec<HitTarget>,
    ) {
        let en = vm.config.is_en();
        let accent = vm.current_raw_accent();
        let pad = 22.0;
        let ix = x + pad;
        let iw = w - pad * 2.0;

        let art_sz = 52.0;
        let art_x = ix;
        let art_y = y + 19.0;
        let tr_t = vm.track_anim.clamp(0.0, 1.0);
        let tr_ease = 1.0 - (1.0 - tr_t).powi(3);
        if tr_ease < 0.995 {
            if let Some((pw, ph, ref pdata)) = vm.prev_album_rgba {
                self.blit_rgba(pm, s, pdata, pw, ph, art_x, art_y, art_sz, art_sz, 1.0 - tr_ease, 14.0);
            }
        }
        if let Some((aw, ah, ref data)) = vm.album_rgba {
            let pop = 0.94 + 0.06 * tr_ease;
            let draw_sz = art_sz * pop;
            let d_off = (art_sz - draw_sz) * 0.5;
            self.blit_rgba(pm, s, data, aw, ah, art_x + d_off, art_y + d_off, draw_sz, draw_sz, tr_ease, 14.0 * pop);
            self.stroke_rounded(pm, s, art_x + d_off + 0.4, art_y + d_off + 0.4, draw_sz - 0.8, draw_sz - 0.8, (14.0 * pop - 0.4).max(2.0), (255, 255, 255, (30.0 * tr_ease) as u8), 0.7);
        } else if vm.prev_album_rgba.is_none() {
            self.fill_rounded(pm, s, art_x, art_y, art_sz, art_sz, 14.0, (255, 255, 255, 16));
            self.draw_icon(pm, s, "music", art_x + art_sz * 0.5, art_y + art_sz * 0.5, 20.0, C_SECONDARY);
        }

        let tx = art_x + art_sz + 13.0;
        let tw = iw - art_sz - 50.0;
        let title = if vm.media.available && !vm.media.title.is_empty() {
            vm.media.title.as_str()
        } else if en {
            "Not Playing"
        } else {
            "Tidak Ada Lagu"
        };
        let app_clean = clean_app_name(&vm.media.app);
        let artist = if vm.media.available {
            if !vm.media.artist.is_empty() {
                vm.media.artist.clone()
            } else if !app_clean.is_empty() {
                app_clean
            } else {
                "Windows Media".into()
            }
        } else if en {
            "Spotify · YouTube · Browser".into()
        } else {
            "Spotify · YouTube · Browser".into()
        };

        let has_ver_btn = !vm.lyrics.is_empty() && vm.lyric_candidates.len() > 1;
        let right_chips_w = if has_ver_btn { 40.0 } else { 0.0 };
        let artist_w = (tw - right_chips_w).max(60.0);

        let tr_dy = (1.0 - tr_ease) * 6.0;
        let title_a = (64.0 + 191.0 * tr_ease).clamp(0.0, 255.0) as u8;
        let artist_a = (38.0 + 104.0 * tr_ease).clamp(0.0, 255.0) as u8;
        self.draw_text_tracked(pm, s, title, tx, art_y + 17.0 + tr_dy, tw, 15.0, FontWeight::LyricSoft, -0.015, (255, 255, 255, title_a), Align::Left);
        self.draw_text_tracked(pm, s, &artist, tx, art_y + 36.0 + tr_dy * 0.85, artist_w, 13.0, FontWeight::Regular, -0.008, (255, 255, 255, artist_a), Align::Left);

        if vm.media.available {
            self.draw_waveform(pm, s, ix + iw - 23.0, art_y + 12.0, vm.eq_phase, vm.media.playing, accent);
        }
        self.draw_ghost_icon_btn(pm, s, ix + iw - 24.0, art_y + 30.0, 22.0, "up", 9.5, false, Some((255, 255, 255, 92)), Action::Collapse, hits);
        if has_ver_btn {
            let vw = 36.0;
            let chip_r = ix + iw - 28.0 - vw;
            let chip_y = art_y + 31.0;
            let v_lbl = format!("{}/{}", vm.lyric_candidate_idx + 1, vm.lyric_candidates.len());
            let v_hov = hit_check(self.local_hover, chip_r, chip_y, vw, 20.0);
            self.fill_rounded(pm, s, chip_r, chip_y, vw, 20.0, 10.0, if v_hov { C_SURFACE_HOVER } else { C_SURFACE });
            self.draw_text_tracked(
                pm,
                s,
                &v_lbl,
                chip_r,
                chip_y + 10.0,
                vw,
                9.8,
                FontWeight::Medium,
                0.0,
                if v_hov { C_PURE_WHITE } else { C_SECONDARY },
                Align::Center,
            );
            hits.push(HitTarget {
                x: chip_r,
                y: chip_y,
                w: vw,
                h: 20.0,
                action: Action::CycleLyricCandidate,
            });
        }

        if vm.lyrics.is_empty() {
            let lyr_y = y + 96.0;
            let hint = if vm.lyrics_loading {
                if en { "Finding lyrics…" } else { "Mencari lirik…" }
            } else if vm.media.available {
                if en { "No synced lyrics" } else { "Lirik tidak tersedia" }
            } else if en {
                "Play music to show live lyrics"
            } else {
                "Putar lagu untuk lirik live"
            };
            self.draw_text_tracked(pm, s, hint, ix, lyr_y + 4.0, iw, 12.5, FontWeight::LyricSoft, 0.004, (255, 255, 255, 64), Align::Left);
        } else {
            let stage_top = y + 74.0;
            let stage_bot = y + h - 70.0;
            let fade_y = 10.0;
            let center_y = (stage_top + stage_bot) * 0.5 + 1.0;
            let row_step = 21.0;
            let scroll = vm.lyric_scroll;
            let settle = (1.0 - scroll.abs()).clamp(0.0, 1.0);

            if let Some((wait_prog, rem_s)) = vm.lyric_wait_info() {
                self.draw_lyric_breathing_dots(
                    pm,
                    s,
                    ix + 6.0,
                    center_y - 2.0,
                    3.2,
                    11.0,
                    wait_prog,
                    rem_s,
                    vm.eq_phase,
                    accent,
                    Align::Left,
                );
                let next_vocal = vm
                    .current_lyric_info()
                    .and_then(|(i, _, _)| vm.lyrics.get(i + 1))
                    .or_else(|| vm.lyrics.first());
                if let Some(next_line) = next_vocal {
                    if !is_instrumental_lyric(&next_line.text) {
                        self.draw_lyric_line_masked(
                            pm,
                            s,
                            &next_line.text,
                            ix,
                            center_y + row_step,
                            iw,
                            12.2,
                            FontWeight::Medium,
                            -0.010,
                            (255, 255, 255, 90),
                            Align::Left,
                            stage_top,
                            stage_bot,
                            fade_y,
                        );
                    }
                }
            } else if let Some((i, active_text, prog)) = vm.current_lyric_info() {
                if scroll > 0.04 && i >= 2 {
                    let txt2 = &vm.lyrics[i - 2].text;
                    if !is_instrumental_lyric(txt2) {
                        let y2 = center_y - row_step * 2.0 + row_step * scroll;
                        let a2 = (46.0 * scroll).clamp(0.0, 255.0) as u8;
                        if a2 > 3 {
                            self.draw_lyric_line_masked(
                                pm,
                                s,
                                txt2,
                                ix,
                                y2,
                                iw,
                                12.0,
                                FontWeight::Medium,
                                -0.010,
                                (255, 255, 255, a2),
                                Align::Left,
                                stage_top,
                                stage_bot,
                                fade_y,
                            );
                        }
                    }
                }

                let tr_cur = if vm.config.lyrics_translate {
                    vm.lyric_translations
                        .get(i)
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                } else {
                    None
                };

                if i >= 1 {
                    let prev_txt = &vm.lyrics[i - 1].text;
                    if !is_instrumental_lyric(prev_txt) {
                        let prev_lift = if tr_cur.is_some() { 4.5 } else { 0.0 };
                        let prev_y = center_y - row_step - prev_lift + row_step * scroll;
                        let prev_s = scroll.max(0.0);
                        let prev_a = (48.0 + 175.0 * prev_s).clamp(0.0, 255.0) as u8;
                        let prev_sz = 12.0 + 3.2 * prev_s;
                        self.draw_lyric_line_masked(
                            pm,
                            s,
                            prev_txt,
                            ix,
                            prev_y,
                            iw,
                            prev_sz,
                            FontWeight::Medium,
                            -0.010,
                            (255, 255, 255, prev_a),
                            Align::Left,
                            stage_top,
                            stage_bot,
                            fade_y,
                        );
                    }
                }

                let active_y = if tr_cur.is_some() {
                    center_y - 5.5 + row_step * scroll
                } else {
                    center_y + row_step * scroll
                };
                let settle_ease = 1.0 - (1.0 - settle).powi(2);
                let target_sz = if tr_cur.is_some() { 15.2 } else { 16.5 };
                let active_sz = 12.8 + (target_sz - 12.8) * settle_ease;
                let sung_a = (135.0 + 120.0 * settle_ease).clamp(0.0, 255.0) as u8;
                let unsung_a = (62.0 + 42.0 * settle_ease).clamp(0.0, 255.0) as u8;
                let line_float = if vm.config.lyric_karaoke {
                    1.35
                } else {
                    1.05 + 0.45 * (vm.eq_phase * 0.55).sin()
                };
                let smooth_prog = if vm.config.lyric_karaoke && vm.media.playing {
                    vm.lyric_karaoke_cur
                } else {
                    prog
                };
                self.draw_lyric_sing_line(
                    pm,
                    s,
                    active_text,
                    ix,
                    active_y,
                    iw,
                    active_sz,
                    FontWeight::Bold,
                    -0.015,
                    (255, 255, 255, sung_a),
                    (255, 255, 255, unsung_a),
                    accent,
                    smooth_prog,
                    line_float,
                    Align::Left,
                    stage_top,
                    stage_bot,
                    fade_y,
                );
                if let Some(tr_txt) = tr_cur {
                    let tr_a = (178.0 * settle).clamp(0.0, 220.0) as u8;
                    if tr_a > 6 {
                        self.draw_lyric_line_masked(
                            pm,
                            s,
                            tr_txt,
                            ix,
                            active_y + 15.5,
                            iw,
                            11.2,
                            FontWeight::Regular,
                            -0.004,
                            (174, 212, 255, tr_a),
                            Align::Left,
                            stage_top,
                            stage_bot,
                            fade_y,
                        );
                    }
                }

                if i + 1 < vm.lyrics.len() {
                    let next_txt = &vm.lyrics[i + 1].text;
                    if !is_instrumental_lyric(next_txt) {
                        let next_gap = if tr_cur.is_some() { row_step + 11.0 } else { row_step };
                        let next_y = center_y + next_gap + row_step * scroll;
                        let next_a = (50.0 + 52.0 * settle).clamp(0.0, 255.0) as u8;
                        self.draw_lyric_line_masked(
                            pm,
                            s,
                            next_txt,
                            ix,
                            next_y,
                            iw,
                            12.2,
                            FontWeight::Medium,
                            -0.010,
                            (255, 255, 255, next_a),
                            Align::Left,
                            stage_top,
                            stage_bot,
                            fade_y,
                        );
                    }
                }

                if scroll > 0.04 && i + 2 < vm.lyrics.len() {
                    let next2_txt = &vm.lyrics[i + 2].text;
                    if !is_instrumental_lyric(next2_txt) {
                        let next2_y = center_y + row_step * 2.0 + row_step * scroll;
                        let next2_a = (50.0 * (1.0 - scroll).clamp(0.0, 1.0)).clamp(0.0, 255.0) as u8;
                        if next2_a > 3 {
                            self.draw_lyric_line_masked(
                                pm,
                                s,
                                next2_txt,
                                ix,
                                next2_y,
                                iw,
                                12.2,
                                FontWeight::Medium,
                                -0.010,
                                (255, 255, 255, next2_a),
                                Align::Left,
                                stage_top,
                                stage_bot,
                                fade_y,
                            );
                        }
                    }
                }
            }
        }

        let scrub_cy = y + h - 63.0;
        let bar_x = ix + 38.0;
        let bar_w = iw - 80.0;
        let can_seek = vm.media.available && vm.media.duration.is_finite() && vm.media.duration > 0.0;
        let bar_hov = can_seek
            && (vm.scrub_preview_ratio.is_some()
                || hit_check(self.local_hover, bar_x - 4.0, scrub_cy - 11.0, bar_w + 8.0, 22.0));
        let disp_pos = if can_seek {
            let p = vm.scrub_preview_ratio
                .map(|r| (r.clamp(0.0, 1.0) as f64) * vm.media.duration)
                .unwrap_or(vm.media.position);
            if p.is_finite() { p.clamp(0.0, vm.media.duration) } else { 0.0 }
        } else {
            if vm.media.position.is_finite() { vm.media.position.max(0.0) } else { 0.0 }
        };
        let elapsed = format_clock(disp_pos);
        let remaining = if vm.media.duration > 0.0 {
            format!("-{}", format_clock((vm.media.duration - disp_pos).max(0.0)))
        } else {
            "0:00".into()
        };
        let time_col = if vm.scrub_preview_ratio.is_some() {
            C_PURE_WHITE
        } else {
            (255, 255, 255, 128)
        };
        self.draw_text_tracked(pm, s, &elapsed, ix, scrub_cy, 34.0, 10.5, FontWeight::Medium, 0.0, time_col, Align::Left);
        self.draw_text_tracked(pm, s, &remaining, ix + iw - 38.0, scrub_cy, 38.0, 10.5, FontWeight::Medium, 0.0, time_col, Align::Right);

        let bar_h = if bar_hov { 7.0 } else { 5.5 };
        self.fill_rounded(
            pm,
            s,
            bar_x,
            scrub_cy - bar_h * 0.5,
            bar_w,
            bar_h,
            bar_h * 0.5,
            if bar_hov { (255, 255, 255, 72) } else { (255, 255, 255, 52) },
        );
        if can_seek {
            let ratio = (disp_pos / vm.media.duration).clamp(0.0, 1.0) as f32;
            let fill_w = (bar_w * ratio).max(bar_h);
            self.fill_rounded(pm, s, bar_x, scrub_cy - bar_h * 0.5, fill_w, bar_h, bar_h * 0.5, C_PURE_WHITE);
            if bar_hov {
                let knob_x = bar_x + bar_w * ratio;
                let knob_r = if vm.scrub_preview_ratio.is_some() { 6.4 } else { 5.2 };
                self.fill_circle(pm, s, knob_x, scrub_cy, knob_r + 2.0, (255, 255, 255, 42));
                self.fill_circle(pm, s, knob_x, scrub_cy, knob_r, C_PURE_WHITE);
            }
            hits.push(HitTarget {
                x: bar_x - 4.0,
                y: scrub_cy - 11.0,
                w: bar_w + 8.0,
                h: 22.0,
                action: Action::SeekBar,
            });
        }

        let ctrl_cy = y + h - 30.0;
        let mid_x = x + w * 0.5;

        self.draw_ghost_icon_btn(pm, s, ix - 2.0, ctrl_cy - 14.0, 28.0, "quote", 13.5, false, Some((255, 255, 255, 92)), Action::ImportLrc, hits);
        if !vm.lyrics.is_empty() {
            let sy = ctrl_cy - 11.0;
            let sh = 22.0;
            let mx = ix + 30.0;
            let m_hov = hit_check(self.local_hover, mx, sy, 20.0, sh);
            if m_hov {
                self.fill_rounded(pm, s, mx, sy, 20.0, sh, 11.0, C_SURFACE_HOVER);
            }
            self.draw_text_tracked(pm, s, "−", mx, ctrl_cy, 20.0, 13.0, FontWeight::Medium, 0.0, if m_hov { C_PURE_WHITE } else { C_MUTED }, Align::Center);
            hits.push(HitTarget { x: mx, y: sy, w: 20.0, h: sh, action: Action::OffsetLrc(-2) });

            let px = if vm.lyric_offset.abs() >= 0.05 {
                let off_s = format!("{:+.1}s", vm.lyric_offset);
                let ox = mx + 20.0;
                let o_hov = hit_check(self.local_hover, ox, sy, 34.0, sh);
                self.draw_text_tracked(pm, s, &off_s, ox, ctrl_cy, 34.0, 10.2, FontWeight::Medium, -0.01, if o_hov { C_PURE_WHITE } else { C_SECONDARY }, Align::Center);
                hits.push(HitTarget { x: ox, y: sy, w: 34.0, h: sh, action: Action::OffsetLrc(0) });
                ox + 34.0
            } else {
                mx + 22.0
            };
            let p_hov = hit_check(self.local_hover, px, sy, 20.0, sh);
            if p_hov {
                self.fill_rounded(pm, s, px, sy, 20.0, sh, 11.0, C_SURFACE_HOVER);
            }
            self.draw_text_tracked(pm, s, "+", px, ctrl_cy, 20.0, 13.0, FontWeight::Medium, 0.0, if p_hov { C_PURE_WHITE } else { C_MUTED }, Align::Center);
            hits.push(HitTarget { x: px, y: sy, w: 20.0, h: sh, action: Action::OffsetLrc(2) });
        }

        self.draw_ghost_icon_btn(pm, s, mid_x - 76.0, ctrl_cy - 19.0, 38.0, "prev", 19.0, false, Some((255, 255, 255, 240)), Action::MediaPrev, hits);
        self.draw_ghost_icon_btn(
            pm,
            s,
            mid_x - 22.0,
            ctrl_cy - 22.0,
            44.0,
            if vm.media.playing { "pause" } else { "play" },
            25.0,
            false,
            Some(C_PURE_WHITE),
            Action::MediaPlayPause,
            hits,
        );
        self.draw_ghost_icon_btn(pm, s, mid_x + 38.0, ctrl_cy - 19.0, 38.0, "next", 19.0, false, Some((255, 255, 255, 240)), Action::MediaNext, hits);

        self.draw_ghost_icon_btn(pm, s, ix + iw - 82.0, ctrl_cy - 14.0, 26.0, "bell", 12.5, false, Some((255, 255, 255, 84)), Action::SelectTab(Tab::Notifications), hits);
        if vm.unread_notifications > 0 {
            self.fill_circle(pm, s, ix + iw - 62.5, ctrl_cy - 8.5, 2.9, C_BLUE);
        }
        self.draw_ghost_icon_btn(pm, s, ix + iw - 54.0, ctrl_cy - 14.0, 26.0, "transfer", 12.5, false, Some((255, 255, 255, 84)), Action::SelectTab(Tab::Transfer), hits);
        self.draw_ghost_icon_btn(pm, s, ix + iw - 26.0, ctrl_cy - 14.0, 26.0, "more", 13.5, false, Some((255, 255, 255, 92)), Action::SelectTab(Tab::Settings), hits);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_capture_tab(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        hits: &mut Vec<HitTarget>,
    ) {
        let en = vm.config.is_en();
        let gap = 8.0;
        let tile_w = (w - gap * 2.0) / 3.0;
        let tile_h = 98.0;
        let tiles = [
            (
                "screen",
                if en { "Full Screen" } else { "Layar Penuh" },
                if en { "PNG + Copy" } else { "PNG + Salin" },
                Action::CaptureFullScreen,
            ),
            (
                "crop",
                if en { "Select Area" } else { "Pilih Area" },
                "Win+Shift+S",
                Action::SnipArea,
            ),
            (
                "record",
                if en { "Record" } else { "Rekam" },
                "Win+Shift+R",
                Action::RecordArea,
            ),
        ];
        for (i, (icon, title, sub, act)) in tiles.into_iter().enumerate() {
            let tx = x + (i as f32) * (tile_w + gap);
            let ty = y + 8.0;
            let hov = hit_check(self.local_hover, tx, ty, tile_w, tile_h);
            self.fill_rounded(pm, s, tx, ty, tile_w, tile_h, 16.0, if hov { C_SURFACE_HOVER } else { C_SURFACE_SOFT });
            self.stroke_rounded(pm, s, tx + 0.5, ty + 0.5, tile_w - 1.0, tile_h - 1.0, 15.5, C_HAIRLINE, 0.9);
            self.draw_icon(pm, s, icon, tx + tile_w * 0.5, ty + 32.0, 20.0, C_PURE_WHITE);
            self.draw_text_tracked(pm, s, title, tx + 6.0, ty + 62.0, tile_w - 12.0, 12.0, FontWeight::Medium, 0.0, C_PURE_WHITE, Align::Center);
            self.draw_text_tracked(pm, s, sub, tx + 6.0, ty + 79.0, tile_w - 12.0, 10.4, FontWeight::Regular, 0.0, C_SECONDARY, Align::Center);
            hits.push(HitTarget { x: tx, y: ty, w: tile_w, h: tile_h, action: act });
        }

        let by = y + h - 28.0;
        let info = if !vm.capture_status.is_empty() {
            vm.capture_status.as_str()
        } else if en {
            "Saved to Pictures\\Lunare"
        } else {
            "Tersimpan di Pictures\\Lunare"
        };
        self.draw_text_tracked(pm, s, info, x + 2.0, by + 13.0, w - 102.0, 10.8, FontWeight::Regular, 0.0, C_SECONDARY, Align::Left);
        self.draw_pill_btn(
            pm,
            s,
            vm,
            x + w - 96.0,
            by,
            96.0,
            26.0,
            if en { "Open Folder" } else { "Buka Folder" },
            false,
            false,
            Action::OpenPicturesFolder,
            hits,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_controls_tab(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        hits: &mut Vec<HitTarget>,
    ) {
        let en = vm.config.is_en();
        self.draw_segmented(
            pm,
            s,
            x,
            y + 4.0,
            (w - 102.0).max(260.0),
            26.0,
            &[
                (if en { "System" } else { "Sistem" }, Some(Action::SetControlSub(0))),
                ("Audio", Some(Action::SetControlSub(1))),
                (if en { "Voice" } else { "Suara" }, Some(Action::SetControlSub(2))),
                ("Clip", Some(Action::SetControlSub(3))),
                (if en { "DL" } else { "Unduh" }, Some(Action::SetControlSub(4))),
                ("File", Some(Action::SetControlSub(5))),
            ],
            vm.control_sub as usize,
            hits,
        );

        let muted = vm.mic_muted.unwrap_or(false);
        let mic_w = 94.0;
        let mic_x = x + w - mic_w;
        let mic_hov = hit_check(self.local_hover, mic_x, y + 4.0, mic_w, 26.0);
        self.fill_rounded(pm, s, mic_x, y + 4.0, mic_w, 26.0, 13.0, if mic_hov { C_SURFACE_HOVER } else { C_SURFACE });
        let show_dot = muted || vm.privacy.mic_in_use;
        if muted {
            self.fill_circle(pm, s, mic_x + 14.0, y + 17.0, 3.2, C_RED);
        } else if vm.privacy.mic_in_use {
            self.fill_circle(pm, s, mic_x + 14.0, y + 17.0, 3.2, C_ORANGE);
        }
        let mic_lbl = match (muted, en) {
            (true, true) => "Mic Muted",
            (false, true) => "Mic Live",
            (true, false) => "Mic Mati",
            (false, false) => "Mic Aktif",
        };
        let mic_tx = if show_dot { mic_x + 24.0 } else { mic_x + 8.0 };
        let mic_tw = if show_dot { mic_w - 30.0 } else { mic_w - 16.0 };
        self.draw_text_tracked(pm, s, mic_lbl, mic_tx, y + 17.0, mic_tw, 11.4, FontWeight::Medium, -0.01, C_PURE_WHITE, if show_dot { Align::Left } else { Align::Center });
        hits.push(HitTarget { x: mic_x, y: y + 4.0, w: mic_w, h: 26.0, action: Action::ToggleMicMute });

        let body_y = y + 40.0;
        let body_h = h - 42.0;

        if vm.control_sub == 0 {
            let half_w = (w - 18.0) * 0.5;
            let cpu_col = if vm.sys.cpu_pct >= 88 {
                C_RED
            } else if vm.sys.cpu_pct >= 72 {
                C_ORANGE
            } else {
                C_PURE_WHITE
            };
            self.draw_text_tracked(pm, s, "CPU", x + 2.0, body_y + 10.0, 60.0, 11.8, FontWeight::Medium, 0.0, C_SECONDARY, Align::Left);
            let cpu_s = format!("{}%", vm.sys.cpu_pct);
            self.draw_text_tracked(pm, s, &cpu_s, x + half_w - 64.0, body_y + 10.0, 62.0, 13.0, FontWeight::Bold, 0.0, C_PURE_WHITE, Align::Right);
            let track_w = (half_w - 4.0).max(4.0);
            self.fill_rounded(pm, s, x + 2.0, body_y + 24.0, track_w, 5.5, 2.75, (255, 255, 255, 36));
            let cpu_fill = (track_w * (vm.sys.cpu_pct as f32 / 100.0)).clamp(4.0, track_w);
            self.fill_rounded(pm, s, x + 2.0, body_y + 24.0, cpu_fill, 5.5, 2.75, cpu_col);

            let rx = x + half_w + 18.0;
            let ram_col = if vm.sys.ram_pct >= 90 {
                C_RED
            } else if vm.sys.ram_pct >= 78 {
                C_ORANGE
            } else {
                (215, 220, 232, 255)
            };
            self.draw_text_tracked(pm, s, "RAM", rx + 2.0, body_y + 10.0, 44.0, 11.8, FontWeight::Medium, 0.0, C_SECONDARY, Align::Left);
            let ram_s = if vm.sys.ram_total_gb > 0.1 {
                format!("{:.1}/{:.0} GB ({}%)", vm.sys.ram_used_gb, vm.sys.ram_total_gb, vm.sys.ram_pct)
            } else {
                format!("{}%", vm.sys.ram_pct)
            };
            self.draw_text_tracked(pm, s, &ram_s, rx + 46.0, body_y + 10.0, half_w - 48.0, 11.8, FontWeight::Bold, 0.0, C_PURE_WHITE, Align::Right);
            self.fill_rounded(pm, s, rx + 2.0, body_y + 24.0, track_w, 5.5, 2.75, (255, 255, 255, 36));
            let ram_fill = (track_w * (vm.sys.ram_pct as f32 / 100.0)).clamp(4.0, track_w);
            self.fill_rounded(pm, s, rx + 2.0, body_y + 24.0, ram_fill, 5.5, 2.75, ram_col);

            let py = body_y + 44.0;
            self.fill_rect(pm, s, x + 2.0, py, w - 4.0, 1.0, C_HAIRLINE);
            let p_cy = py + 23.0;
            let (p_col, p_txt) = match &vm.ping_status {
                PingStatus::Idle => (C_MUTED, if en { "Ready".into() } else { "Siap".into() }),
                PingStatus::Testing => (C_SECONDARY, if en { "Testing…".into() } else { "Menguji…".into() }),
                PingStatus::Ok(ms) => {
                    let c = if *ms < 90 {
                        C_PURE_WHITE
                    } else if *ms < 160 {
                        C_ORANGE
                    } else {
                        C_RED
                    };
                    (c, format!("{ms} ms"))
                }
                PingStatus::Err(e) => (C_RED, e.clone()),
            };
            self.draw_text_tracked(pm, s, "Ping", x + 2.0, p_cy, 36.0, 12.0, FontWeight::Medium, 0.0, C_SECONDARY, Align::Left);
            self.draw_pill_btn(pm, s, vm, x + 42.0, py + 10.0, 94.0, 26.0, vm.ping_host, false, false, Action::CyclePingHost, hits);
            self.draw_text_tracked(pm, s, &p_txt, x + 144.0, p_cy, 126.0, 12.6, FontWeight::Bold, 0.0, p_col, Align::Left);

            self.draw_pill_btn(
                pm,
                s,
                vm,
                x + w - 152.0,
                py + 10.0,
                62.0,
                26.0,
                if en { "Ping" } else { "Tes" },
                true,
                false,
                Action::RunPingTest,
                hits,
            );
            let pill_lbl = if en { "In Pill" } else { "Di Pill" };
            self.draw_pill_btn(
                pm,
                s,
                vm,
                x + w - 82.0,
                py + 10.0,
                82.0,
                26.0,
                pill_lbl,
                vm.config.show_sys_pill,
                false,
                Action::ToggleSysPill,
                hits,
            );

            let pwr_y = body_y + 92.0;
            self.fill_rect(pm, s, x + 2.0, pwr_y, w - 4.0, 1.0, C_HAIRLINE);
            let gap = 8.0;
            let bw = (w - gap * 3.0) / 4.0;
            let bh = 38.0;
            let by = pwr_y + 12.0;
            let power_items: [(&'static str, &str, &str, &str); 4] = [
                ("lock", "lock", if en { "Lock" } else { "Kunci" }, if en { "Lock" } else { "Kunci" }),
                ("sleep", "moon", if en { "Sleep" } else { "Tidur" }, if en { "Sleep" } else { "Tidur" }),
                ("restart", "reset", "Restart", if en { "Confirm?" } else { "Yakin?" }),
                ("shutdown", "power", if en { "Shutdown" } else { "Matikan" }, if en { "Confirm?" } else { "Yakin?" }),
            ];
            for (i, (key, icon, lbl, confirm_lbl)) in power_items.into_iter().enumerate() {
                let bx = x + (i as f32) * (bw + gap);
                let confirming = vm.pending_power_confirm == Some(key);
                let hov = hit_check(self.local_hover, bx, by, bw, bh);
                let bg = if confirming {
                    if key == "shutdown" { C_RED } else { C_ORANGE }
                } else if hov {
                    C_SURFACE_HOVER
                } else {
                    C_SURFACE_SOFT
                };
                let fg = if confirming { C_PURE_WHITE } else if key == "shutdown" { (255, 130, 124, 255) } else { C_WHITE };
                self.fill_rounded(pm, s, bx, by, bw, bh, 12.0, bg);
                self.draw_icon(pm, s, icon, bx + 20.0, by + bh * 0.5, 12.5, fg);
                self.draw_text_tracked(
                    pm,
                    s,
                    if confirming { confirm_lbl } else { lbl },
                    bx + 32.0,
                    by + bh * 0.5,
                    bw - 38.0,
                    12.0,
                    FontWeight::Medium,
                    -0.01,
                    fg,
                    Align::Left,
                );
                hits.push(HitTarget { x: bx, y: by, w: bw, h: bh, action: Action::PowerAction(key) });
            }

            let util_y = by + bh + 8.0;
            let uw = (w - gap * 2.0) / 3.0;
            let uh = 30.0;
            let quick_tools: [(&'static str, &str, &str); 3] = [
                ("taskmgr", "controls", "Task Manager"),
                ("control", "settings", "Control Panel"),
                ("search", "spark", if en { "Search App" } else { "Cari Aplikasi" }),
            ];
            for (i, (key, icon, lbl)) in quick_tools.into_iter().enumerate() {
                let ux = x + (i as f32) * (uw + gap);
                let hov = hit_check(self.local_hover, ux, util_y, uw, uh);
                self.fill_rounded(pm, s, ux, util_y, uw, uh, 10.0, if hov { C_SURFACE_HOVER } else { C_SURFACE_SOFT });
                self.draw_icon(pm, s, icon, ux + 18.0, util_y + uh * 0.5, 11.5, C_SECONDARY);
                self.draw_text_tracked(pm, s, lbl, ux + 30.0, util_y + uh * 0.5, uw - 36.0, 11.4, FontWeight::Medium, -0.01, C_WHITE, Align::Left);
                hits.push(HitTarget { x: ux, y: util_y, w: uw, h: uh, action: Action::WinShortcut(key) });
            }
        } else if vm.control_sub == 1 {
            let list_h = body_h - 34.0;
            if vm.audio_outputs.is_empty() {
                let empty = if en {
                    "No active audio output devices detected."
                } else {
                    "Tidak ada perangkat output audio aktif."
                };
                self.draw_text_tracked(pm, s, empty, x + 2.0, body_y + 28.0, w - 4.0, 12.2, FontWeight::Regular, 0.0, C_MUTED, Align::Left);
            } else {
                let row_h = 34.0;
                let max_rows = (list_h / row_h).floor().max(1.0) as usize;
                for (i, dev) in vm.audio_outputs.iter().take(max_rows).enumerate() {
                    let ry = body_y + (i as f32) * row_h;
                    let hov = hit_check(self.local_hover, x, ry + 2.0, w, row_h - 4.0);
                    if dev.is_default {
                        self.fill_rounded(pm, s, x, ry + 2.0, w, row_h - 4.0, 10.0, (255, 255, 255, 22));
                    } else if hov {
                        self.fill_rounded(pm, s, x, ry + 2.0, w, row_h - 4.0, 10.0, C_SURFACE_SOFT);
                    }
                    let ic = if dev.is_bluetooth { "headphones" } else { "vol_high" };
                    let ic_col = if dev.is_default {
                        if dev.is_bluetooth { C_BLUE } else { C_PURE_WHITE }
                    } else {
                        C_SECONDARY
                    };
                    self.draw_icon(pm, s, ic, x + 16.0, ry + row_h * 0.5, 12.5, ic_col);
                    let meta = match (dev.is_bluetooth, dev.battery_pct) {
                        (true, Some(p)) => format!("BT · {p}%"),
                        (true, None) => "Bluetooth".into(),
                        (false, _) if dev.is_default => if en { "Active" } else { "Aktif" }.into(),
                        _ => String::new(),
                    };
                    let meta_w = if meta.is_empty() { 26.0 } else { 86.0 };
                    self.draw_text_tracked(
                        pm,
                        s,
                        &dev.name,
                        x + 32.0,
                        ry + row_h * 0.5,
                        w - 40.0 - meta_w,
                        12.2,
                        if dev.is_default { FontWeight::Bold } else { FontWeight::Medium },
                        -0.01,
                        if dev.is_default { C_PURE_WHITE } else { C_WHITE },
                        Align::Left,
                    );
                    if !meta.is_empty() {
                        let m_col = if dev.battery_pct.is_some() { (48, 209, 88, 255) } else { C_SECONDARY };
                        self.draw_text_tracked(
                            pm,
                            s,
                            &meta,
                            x + w - meta_w - 24.0,
                            ry + row_h * 0.5,
                            meta_w,
                            11.0,
                            FontWeight::Medium,
                            0.0,
                            m_col,
                            Align::Right,
                        );
                    }
                    if dev.is_default {
                        self.draw_icon(pm, s, "check", x + w - 14.0, ry + row_h * 0.5, 10.5, C_PURE_WHITE);
                    }
                    hits.push(HitTarget {
                        x,
                        y: ry + 2.0,
                        w,
                        h: row_h - 4.0,
                        action: Action::SelectAudioOutput(dev.id.clone()),
                    });
                }
            }
            let by = body_y + body_h - 26.0;
            self.draw_pill_btn(pm, s, vm, x, by, 76.0, 26.0, if en { "Refresh" } else { "Segarkan" }, false, false, Action::RefreshAudioOutputs, hits);
            self.draw_pill_btn(pm, s, vm, x + 84.0, by, 86.0, 26.0, "Bluetooth", false, false, Action::WinShortcut("bluetooth"), hits);
            self.draw_pill_btn(pm, s, vm, x + w - 108.0, by, 108.0, 26.0, if en { "Sound Settings" } else { "Setelan Audio" }, false, false, Action::WinShortcut("sound"), hits);
        } else if vm.control_sub == 2 {
            let is_rec = matches!(vm.voice_state, VoiceUiState::Recording { .. });
            let is_busy = matches!(vm.voice_state, VoiceUiState::Transcribing | VoiceUiState::Installing { .. });
            let top_y = body_y + 2.0;

            if !vm.voice_ai_ready {
                let (btn_lbl, hint) = match &vm.voice_state {
                    VoiceUiState::Installing { pct, stage } => (
                        format!("{} {pct}%", if en { "Installing" } else { "Memasang" }),
                        match stage.as_str() {
                            "engine" => if en { "Downloading local Whisper runtime (~9 MB)…" } else { "Mengunduh mesin Whisper lokal (~9 MB)…" },
                            "extract" => if en { "Unpacking runtime…" } else { "Mengekstrak mesin lokal…" },
                            _ => if en { "Downloading multilingual model (~77 MB)…" } else { "Mengunduh model multi-bahasa (~77 MB)…" },
                        }
                        .to_string(),
                    ),
                    VoiceUiState::Error(e) => (
                        if en { "Retry Local AI Setup" } else { "Coba Pasang Ulang" }.into(),
                        e.clone(),
                    ),
                    _ => (
                        if en { "Install Local AI (~86 MB)" } else { "Pasang AI Lokal (~86 MB)" }.into(),
                        if en {
                            "100% offline speech-to-text (ID & EN). Runs out-of-process so idle RAM stays < 5 MB."
                        } else {
                            "Ketik suara 100% lokal (ID & EN) tanpa cloud. RAM siaga tetap < 5 MB."
                        }
                        .into(),
                    ),
                };
                self.fill_rounded(pm, s, x, top_y, w, 124.0, 14.0, C_SURFACE_SOFT);
                self.draw_icon(pm, s, "mic", x + 28.0, top_y + 30.0, 16.0, C_BLUE);
                self.draw_text_tracked(
                    pm,
                    s,
                    if en { "Local Voice Type (Alt+Shift+Space)" } else { "Ketik Suara Lokal (Alt+Shift+Space)" },
                    x + 48.0,
                    top_y + 24.0,
                    w - 64.0,
                    13.0,
                    FontWeight::Bold,
                    -0.01,
                    C_PURE_WHITE,
                    Align::Left,
                );
                self.draw_text_tracked(
                    pm,
                    s,
                    &hint,
                    x + 48.0,
                    top_y + 44.0,
                    w - 64.0,
                    11.0,
                    FontWeight::Regular,
                    0.0,
                    C_SECONDARY,
                    Align::Left,
                );
                if let VoiceUiState::Installing { pct, .. } = &vm.voice_state {
                    let bar_w = (w - 32.0).max(6.0);
                    self.fill_rounded(pm, s, x + 16.0, top_y + 72.0, bar_w, 6.0, 3.0, (255, 255, 255, 36));
                    let fw = (bar_w * (*pct as f32 / 100.0)).clamp(6.0, bar_w);
                    self.fill_rounded(pm, s, x + 16.0, top_y + 72.0, fw, 6.0, 3.0, C_BLUE);
                }
                self.draw_pill_btn(
                    pm,
                    s,
                    vm,
                    x + 16.0,
                    top_y + 84.0,
                    216.0,
                    28.0,
                    &btn_lbl,
                    !is_busy,
                    is_busy,
                    Action::InstallVoiceAi,
                    hits,
                );
                self.draw_text_tracked(
                    pm,
                    s,
                    if en { "Powered by Whisper.cpp" } else { "Ditenagai Whisper.cpp" },
                    x + 240.0,
                    top_y + 98.0,
                    w - 256.0,
                    10.8,
                    FontWeight::Regular,
                    0.0,
                    C_MUTED,
                    Align::Right,
                );
            } else {
                let rec_lbl = if is_rec {
                    if en { "Stop & Paste" } else { "Selesai & Tempel" }
                } else if matches!(vm.voice_state, VoiceUiState::Transcribing) {
                    if en { "Transcribing…" } else { "Memproses…" }
                } else if en {
                    "Start Voice Type"
                } else {
                    "Mulai Ketik Suara"
                };
                self.draw_pill_btn(pm, s, vm, x, top_y, 176.0, 30.0, rec_lbl, !is_busy, is_rec, Action::ToggleVoiceType, hits);
                let lang_lbl = match vm.voice_lang {
                    "id" => "Lang: ID",
                    "en" => "Lang: EN",
                    _ => "Lang: Auto",
                };
                self.draw_pill_btn(pm, s, vm, x + 184.0, top_y, 92.0, 30.0, lang_lbl, false, false, Action::CycleVoiceLang, hits);
                if !vm.voice_history.is_empty() {
                    self.draw_pill_btn(pm, s, vm, x + w - 72.0, top_y, 72.0, 30.0, if en { "Clear" } else { "Hapus" }, false, false, Action::ClearVoiceHistory, hits);
                } else {
                    self.draw_text_tracked(pm, s, "Alt+Shift+Space", x + 284.0, top_y + 15.0, w - 288.0, 10.8, FontWeight::Medium, 0.0, C_MUTED, Align::Right);
                }

                if let VoiceUiState::Error(ref err) = vm.voice_state {
                    self.draw_text_tracked(pm, s, err, x + 2.0, top_y + 46.0, w - 4.0, 11.4, FontWeight::Regular, 0.0, C_ORANGE, Align::Left);
                } else if vm.voice_history.is_empty() {
                    let tip = if en {
                        "Press Alt+Shift+Space anywhere, speak naturally, press again to auto-paste."
                    } else {
                        "Tekan Alt+Shift+Space di aplikasi mana saja, bicara santai, tekan lagi untuk tempel."
                    };
                    self.draw_text_tracked(pm, s, tip, x + 2.0, top_y + 56.0, w - 4.0, 11.8, FontWeight::Regular, 0.0, C_MUTED, Align::Left);
                } else {
                    let row_h = 30.0;
                    let max_rows = ((body_h - 42.0) / row_h).floor().max(1.0) as usize;
                    for (i, item) in vm.voice_history.iter().take(max_rows).enumerate() {
                        let ry = top_y + 40.0 + (i as f32) * row_h;
                        if i > 0 {
                            self.fill_rect(pm, s, x + 2.0, ry, w - 4.0, 1.0, C_HAIRLINE);
                        }
                        self.draw_text_tracked(pm, s, item, x + 2.0, ry + 15.0, w - 34.0, 11.8, FontWeight::Regular, 0.0, C_WHITE, Align::Left);
                        self.draw_ghost_icon_btn(pm, s, x + w - 26.0, ry + 2.0, 26.0, "copy", 11.2, false, Some(C_SECONDARY), Action::CopyText(item.clone()), hits);
                    }
                }
            }
        } else if vm.control_sub == 3 {
            self.draw_pill_btn(pm, s, vm, x, body_y, 108.0, 28.0, if en { "Capture Text" } else { "Ambil Teks" }, true, false, Action::ClipCapture, hits);
            self.draw_pill_btn(pm, s, vm, x + 116.0, body_y, 100.0, 28.0, if en { "Copy OTP" } else { "Salin OTP" }, false, false, Action::ClipOtp, hits);
            self.draw_pill_btn(pm, s, vm, x + 224.0, body_y, 74.0, 28.0, if en { "Clear" } else { "Hapus" }, false, false, Action::ClipClear, hits);
            if !vm.clips.is_empty() {
                let cnt_lbl = if en { format!("{} saved", vm.clips.len()) } else { format!("{} tersimpan", vm.clips.len()) };
                self.draw_text_tracked(pm, s, &cnt_lbl, x + 306.0, body_y + 14.0, w - 310.0, 10.5, FontWeight::Medium, 0.0, C_MUTED, Align::Right);
            }

            let list_h = body_h - 68.0;
            if vm.clips.is_empty() {
                let empty = if en {
                    "Click Capture Text to save up to 200 clipboard snippets (saved across restarts)."
                } else {
                    "Klik Ambil Teks untuk simpan hingga 200 riwayat clipboard (tersimpan permanen)."
                };
                self.draw_text_tracked(pm, s, empty, x + 2.0, body_y + 56.0, w - 4.0, 12.0, FontWeight::Regular, 0.0, C_MUTED, Align::Left);
            } else {
                let row_h = 30.0;
                let max_rows = (list_h / row_h).floor().max(1.0) as usize;
                let max_skip = vm.clips.len().saturating_sub(max_rows);
                let skip = ((vm.scroll_y / row_h).floor().max(0.0) as usize).min(max_skip);
                for (i, clip) in vm.clips.iter().skip(skip).take(max_rows).enumerate() {
                    let ry = body_y + 38.0 + (i as f32) * row_h;
                    if i > 0 {
                        self.fill_rect(pm, s, x + 2.0, ry, w - 4.0, 1.0, C_HAIRLINE);
                    }
                    let preview: String = clip.chars().take(160).collect();
                    let flat = preview.replace(['\r', '\n'], " ");
                    self.draw_text_tracked(pm, s, &flat, x + 2.0, ry + 15.0, w - 36.0, 12.0, FontWeight::Regular, 0.0, C_WHITE, Align::Left);
                    self.draw_ghost_icon_btn(pm, s, x + w - 26.0, ry + 2.0, 26.0, "copy", 11.5, false, Some(C_SECONDARY), Action::CopyText(clip.clone()), hits);
                }
            }
            let sy = body_y + body_h - 26.0;
            let quick: [(&str, &'static str); 5] = [
                ("Wi-Fi", "wifi"),
                ("Bluetooth", "bluetooth"),
                (if en { "Display" } else { "Layar" }, "display"),
                ("Explorer", "explorer"),
                ("Calc", "calculator"),
            ];
            let gap = 6.0;
            let qw = (w - gap * 4.0) / 5.0;
            for (i, (lbl, act)) in quick.into_iter().enumerate() {
                let bx = x + (i as f32) * (qw + gap);
                self.draw_pill_btn(pm, s, vm, bx, sy, qw, 24.0, lbl, false, false, Action::WinShortcut(act), hits);
            }
        } else if vm.control_sub == 4 {
            let list_h = body_h - 34.0;
            if vm.downloads.is_empty() {
                let empty = if en {
                    "No active Chrome/Edge/Firefox downloads in Downloads."
                } else {
                    "Belum ada unduhan aktif Chrome/Edge/Firefox di folder Downloads."
                };
                self.draw_text_tracked(pm, s, empty, x + 2.0, body_y + 30.0, w - 4.0, 12.2, FontWeight::Regular, 0.0, C_MUTED, Align::Left);
            } else {
                let row_h = 32.0;
                let max_rows = (list_h / row_h).floor().max(1.0) as usize;
                for (i, d) in vm.downloads.iter().take(max_rows).enumerate() {
                    let ry = body_y + (i as f32) * row_h;
                    if i > 0 {
                        self.fill_rect(pm, s, x + 2.0, ry, w - 4.0, 1.0, C_HAIRLINE);
                    }
                    let clean_name = d.name.trim_end_matches(".crdownload").trim_end_matches(".part");
                    self.draw_text_tracked(pm, s, clean_name, x + 2.0, ry + 16.0, w - 166.0, 12.2, FontWeight::Medium, -0.01, C_PURE_WHITE, Align::Left);
                    let speed = if d.speed_bps > 0 {
                        format!("{} · {}/s", format_bytes(d.bytes), format_bytes(d.speed_bps))
                    } else {
                        format_bytes(d.bytes)
                    };
                    self.draw_text_tracked(pm, s, &speed, x + w - 160.0, ry + 16.0, 158.0, 11.2, FontWeight::Medium, 0.0, C_BLUE, Align::Right);
                }
            }
            let by = body_y + body_h - 26.0;
            self.draw_text_tracked(
                pm,
                s,
                if en { "Active downloads appear live in Dynamic Island" } else { "Unduhan aktif otomatis tampil di Dynamic Island" },
                x + 2.0,
                by + 13.0,
                w - 118.0,
                10.8,
                FontWeight::Regular,
                0.0,
                C_MUTED,
                Align::Left,
            );
            self.draw_pill_btn(
                pm,
                s,
                vm,
                x + w - 110.0,
                by,
                110.0,
                26.0,
                if en { "Open Folder" } else { "Buka Folder" },
                false,
                false,
                Action::OpenDownloadsFolder,
                hits,
            );
        } else {
            // Sub-tab 5: 100% Offline File Compress & Convert (JPG/PNG/WebP/PDF)
            let q_idx = match vm.convert_quality {
                0..=55 => 0,
                56..=79 => 1,
                _ => 2,
            };
            self.draw_text_tracked(
                pm,
                s,
                if en { "Quality" } else { "Kualitas" },
                x + 2.0,
                body_y + 14.0,
                110.0,
                12.0,
                FontWeight::Medium,
                -0.01,
                C_WHITE,
                Align::Left,
            );
            self.draw_segmented(
                pm,
                s,
                x + w - 266.0,
                body_y + 1.0,
                266.0,
                26.0,
                &[
                    (if en { "45% Small" } else { "45% Kecil" }, Some(Action::SetConvertQuality(45))),
                    (if en { "70% Balanced" } else { "70% Pas" }, Some(Action::SetConvertQuality(70))),
                    (if en { "88% Crisp" } else { "88% Tajam" }, Some(Action::SetConvertQuality(88))),
                ],
                q_idx,
                hits,
            );

            let row2_y = body_y + 34.0;
            let row3_y = row2_y + 38.0;
            let gap = 7.0;
            let bw = (w - gap * 3.0) / 4.0;
            let bh = 30.0;

            // Row 1: Image tools (100% offline)
            self.draw_file_tool_btn(
                pm,
                s,
                x,
                row2_y,
                bw,
                bh,
                FileIconKind::Image,
                if en { "Compress JPG" } else { "Kompres JPG" },
                true,
                vm.convert_busy,
                Action::RunFileConvert("jpg"),
                hits,
            );
            self.draw_file_tool_btn(
                pm,
                s,
                x + (bw + gap),
                row2_y,
                bw,
                bh,
                FileIconKind::ImagePng,
                if en { "To PNG" } else { "Ke PNG" },
                false,
                vm.convert_busy,
                Action::RunFileConvert("png"),
                hits,
            );
            self.draw_file_tool_btn(
                pm,
                s,
                x + 2.0 * (bw + gap),
                row2_y,
                bw,
                bh,
                FileIconKind::ImageWebp,
                if en { "To WebP" } else { "Ke WebP" },
                false,
                vm.convert_busy,
                Action::RunFileConvert("webp"),
                hits,
            );
            self.draw_convert_arrow_btn(
                pm,
                s,
                x + 3.0 * (bw + gap),
                row2_y,
                bw,
                bh,
                FileIconKind::Image,
                "Img",
                FileIconKind::Pdf,
                "PDF",
                vm.convert_busy,
                Action::RunFileConvert("img2pdf"),
                hits,
            );

            // Row 2: Document & PDF tools (crisp vector icons + arrows, zero ASCII "->")
            self.draw_convert_arrow_btn(
                pm,
                s,
                x,
                row3_y,
                bw,
                bh,
                FileIconKind::Pdf,
                "PDF",
                FileIconKind::Image,
                "JPG",
                vm.convert_busy,
                Action::RunFileConvert("pdf2jpg"),
                hits,
            );
            self.draw_file_tool_btn(
                pm,
                s,
                x + (bw + gap),
                row3_y,
                bw,
                bh,
                FileIconKind::MergePdf,
                if en { "Merge PDF" } else { "Gabung PDF" },
                false,
                vm.convert_busy,
                Action::RunFileConvert("merge_pdf"),
                hits,
            );
            self.draw_convert_arrow_btn(
                pm,
                s,
                x + 2.0 * (bw + gap),
                row3_y,
                bw,
                bh,
                FileIconKind::Pdf,
                "PDF",
                FileIconKind::Word,
                "Word",
                vm.convert_busy,
                Action::RunFileConvert("pdf2word"),
                hits,
            );
            self.draw_convert_arrow_btn(
                pm,
                s,
                x + 3.0 * (bw + gap),
                row3_y,
                bw,
                bh,
                FileIconKind::Word,
                "Doc",
                FileIconKind::Pdf,
                "PDF",
                vm.convert_busy,
                Action::RunFileConvert("office2pdf"),
                hits,
            );

            let status_y = row3_y + 40.0;
            let status_txt = if vm.convert_busy {
                if !vm.convert_status.is_empty() {
                    vm.convert_status.clone()
                } else if en {
                    "Converting offline...".to_string()
                } else {
                    "Lagi proses offline...".to_string()
                }
            } else if !vm.convert_status.is_empty() {
                vm.convert_status.clone()
            } else if en {
                "100% offline. Multi-select supported for Img/Merge PDF. Doc supports Word & PPT."
                    .to_string()
            } else {
                "100% offline. Bisa pilih banyak file untuk Img/Gabung PDF. Doc dukung Word & PPT."
                    .to_string()
            };
            let st_col = if vm.convert_busy { C_BLUE } else if !vm.convert_status.is_empty() { C_WHITE } else { C_MUTED };
            let st_w = if vm.convert_out_dir.is_some() { w - 118.0 } else { w - 4.0 };
            self.draw_text_tracked(
                pm,
                s,
                &status_txt,
                x + 2.0,
                status_y + 13.0,
                st_w,
                11.6,
                FontWeight::Regular,
                0.0,
                st_col,
                Align::Left,
            );
            if vm.convert_out_dir.is_some() {
                self.draw_pill_btn(
                    pm,
                    s,
                    vm,
                    x + w - 110.0,
                    status_y,
                    110.0,
                    26.0,
                    if en { "Open Folder" } else { "Buka Folder" },
                    false,
                    false,
                    Action::OpenConvertFolder,
                    hits,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_ai_tab(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        hits: &mut Vec<HitTarget>,
    ) {
        let en = vm.config.is_en();
        let prov = crate::ai_client::normalize_provider(&vm.config.ai_provider);
        let prov_idx = crate::ai_client::AI_PROVIDERS
            .iter()
            .position(|&p| p == prov)
            .unwrap_or(0);

        if vm.config.ai_api_key.trim().is_empty() {
            // Clean 2-step BYOK setup card
            self.draw_segmented(
                pm,
                s,
                x,
                y + 4.0,
                w,
                28.0,
                &[
                    ("Gemini", Some(Action::SetAiProvider("gemini"))),
                    ("Groq", Some(Action::SetAiProvider("groq"))),
                    ("OpenAI", Some(Action::SetAiProvider("openai"))),
                    ("OpenRouter", Some(Action::SetAiProvider("openrouter"))),
                ],
                prov_idx,
                hits,
            );

            let card_y = y + 42.0;
            let card_h = (h - 72.0).max(96.0);
            self.fill_rounded(pm, s, x, card_y, w, card_h, 14.0, (255, 255, 255, 13));
            self.stroke_rounded(pm, s, x + 0.5, card_y + 0.5, w - 1.0, card_h - 1.0, 13.5, (255, 255, 255, 24), 0.7);

            self.draw_icon(pm, s, "sparkle", x + 24.0, card_y + 24.0, 15.0, C_PURE_WHITE);
            let prov_name = crate::ai_client::provider_label(prov);
            let title = if en {
                format!("Quick AI ({prov_name}) · Bring Your Own Key")
            } else {
                format!("AI Cepat ({prov_name}) · Pakai API Key Sendiri")
            };
            self.draw_text_tracked(
                pm, s, &title, x + 40.0, card_y + 24.0, w - 52.0, 12.8, FontWeight::Bold, -0.01, C_PURE_WHITE, Align::Left,
            );
            let desc = if en {
                "Copy your API key, then click Paste below. Free tier available on Gemini & Groq."
            } else {
                "Copy API key kamu, lalu klik Tempel di bawah. Ada tier gratis di Gemini & Groq."
            };
            self.draw_text_tracked(
                pm, s, desc, x + 16.0, card_y + 46.0, w - 32.0, 11.4, FontWeight::Regular, 0.0, C_SECONDARY, Align::Left,
            );

            let btn_y = card_y + card_h - 42.0;
            self.draw_pill_btn(
                pm,
                s,
                vm,
                x + 16.0,
                btn_y,
                148.0,
                30.0,
                if en { "Paste API Key" } else { "Tempel API Key" },
                true,
                false,
                Action::PasteAiKey,
                hits,
            );
            self.draw_pill_btn(
                pm,
                s,
                vm,
                x + 174.0,
                btn_y,
                138.0,
                30.0,
                if en { "Get Free Key" } else { "Ambil Key Gratis" },
                false,
                false,
                Action::OpenAiKeyUrl,
                hits,
            );

            let foot = if en {
                "Stored locally on your PC and masked on screen · Global shortcut: Alt+Shift+A"
            } else {
                "Tersimpan lokal di PC kamu & otomatis disamarkan · Shortcut: Alt+Shift+A"
            };
            self.draw_text_tracked(
                pm, s, foot, x + 2.0, y + h - 14.0, w - 4.0, 10.6, FontWeight::Regular, 0.0, C_MUTED, Align::Left,
            );
            return;
        }

        // Active Quick Ask UI
        let prov_name = crate::ai_client::provider_label(prov);
        self.draw_pill_btn(
            pm,
            s,
            vm,
            x,
            y + 2.0,
            88.0,
            24.0,
            prov_name,
            false,
            true,
            Action::CycleAiProvider,
            hits,
        );
        let masked = crate::ai_client::mask_api_key(&vm.config.ai_api_key);
        self.draw_text_tracked(
            pm, s, &masked, x + 96.0, y + 14.0, 130.0, 11.2, FontWeight::Medium, 0.0, C_MUTED, Align::Left,
        );
        self.draw_pill_btn(
            pm,
            s,
            vm,
            x + w - 196.0,
            y + 2.0,
            82.0,
            24.0,
            if en { "Swap Key" } else { "Ganti Key" },
            false,
            false,
            Action::PasteAiKey,
            hits,
        );
        self.draw_pill_btn(
            pm,
            s,
            vm,
            x + w - 108.0,
            y + 2.0,
            54.0,
            24.0,
            if en { "Reset" } else { "Hapus" },
            false,
            false,
            Action::ClearAiKey,
            hits,
        );
        self.draw_pill_btn(
            pm,
            s,
            vm,
            x + w - 48.0,
            y + 2.0,
            48.0,
            24.0,
            if en { "New" } else { "Baru" },
            false,
            false,
            Action::ClearAiChat,
            hits,
        );

        let box_y = y + 32.0;
        let box_h = (h - 70.0).max(110.0);

        if vm.ai_messages.is_empty() && !vm.ai_busy && vm.ai_error.is_empty() {
            // Clean empty state with 1-click clipboard helpers
            self.fill_rounded(pm, s, x, box_y, w, box_h, 14.0, (255, 255, 255, 11));
            self.stroke_rounded(pm, s, x + 0.5, box_y + 0.5, w - 1.0, box_h - 1.0, 13.5, (255, 255, 255, 20), 0.7);
            self.draw_icon(pm, s, "sparkle", x + w * 0.5, box_y + 34.0, 20.0, (255, 255, 255, 210));
            self.draw_text_tracked(
                pm,
                s,
                if en { "What can I help with?" } else { "Ada yang bisa dibantu?" },
                x + 14.0,
                box_y + 62.0,
                w - 28.0,
                13.4,
                FontWeight::Bold,
                -0.01,
                C_PURE_WHITE,
                Align::Center,
            );
            let gap = 8.0;
            let bw = (w - 36.0 - gap * 2.0) / 3.0;
            let by = box_y + 84.0;
            self.draw_pill_btn(
                pm, s, vm, x + 18.0, by, bw, 28.0,
                if en { "Summarize" } else { "Ringkas" },
                false, false, Action::AiClipboardAction("summarize"), hits,
            );
            self.draw_pill_btn(
                pm, s, vm, x + 18.0 + bw + gap, by, bw, 28.0,
                if en { "Translate" } else { "Terjemahin" },
                false, false, Action::AiClipboardAction("translate"), hits,
            );
            self.draw_pill_btn(
                pm, s, vm, x + 18.0 + 2.0 * (bw + gap), by, bw, 28.0,
                if en { "Explain" } else { "Jelasin" },
                false, false, Action::AiClipboardAction("explain"), hits,
            );
            let hint = if en {
                "1-click Clipboard actions above, or chat below · Alt+Shift+A"
            } else {
                "Aksi cepat Clipboard di atas, atau langsung chat di bawah · Alt+Shift+A"
            };
            self.draw_text_tracked(
                pm, s, hint, x + 14.0, box_y + box_h - 20.0, w - 28.0, 10.6, FontWeight::Regular, 0.0, C_MUTED, Align::Center,
            );
        } else {
            // Multi-turn LLM chat feed (user bubbles on RIGHT, AI bubbles on LEFT, auto-pinned to bottom)
            let line_h = 16.5;
            let pad_x = 11.0;
            let pad_y = 7.5;
            let msg_gap = 8.0;
            let max_bub_w = w * 0.78;
            let fsz = 11.6;

            struct BubbleItem {
                is_user: bool,
                is_error: bool,
                is_typing: bool,
                lines: Vec<String>,
                bub_w: f32,
                bub_h: f32,
            }

            let mut items: Vec<BubbleItem> = Vec::with_capacity(vm.ai_messages.len() + 2);
            for (is_user, text) in &vm.ai_messages {
                let lines = self.wrap_lines_island(text, max_bub_w - pad_x * 2.0, fsz, FontWeight::Regular, s, 40);
                let mut longest = 28.0f32;
                for l in &lines {
                    let lw = self.measure_text_w(l, fsz * s, FontWeight::Regular, 0.0) / s;
                    if lw > longest {
                        longest = lw;
                    }
                }
                let bub_w = (longest + pad_x * 2.0 + 4.0).clamp(46.0, max_bub_w);
                let bub_h = (lines.len().max(1) as f32) * line_h + pad_y * 2.0;
                items.push(BubbleItem {
                    is_user: *is_user,
                    is_error: false,
                    is_typing: false,
                    lines,
                    bub_w,
                    bub_h,
                });
            }
            if vm.ai_busy {
                let txt = if en { "Thinking…" } else { "Mengetik…" }.to_string();
                let lw = self.measure_text_w(&txt, fsz * s, FontWeight::Medium, 0.0) / s;
                items.push(BubbleItem {
                    is_user: false,
                    is_error: false,
                    is_typing: true,
                    lines: vec![txt],
                    bub_w: (lw + pad_x * 2.0 + 4.0).clamp(64.0, max_bub_w),
                    bub_h: line_h + pad_y * 2.0,
                });
            } else if !vm.ai_error.is_empty() {
                let lines = self.wrap_lines_island(&vm.ai_error, max_bub_w - pad_x * 2.0, fsz, FontWeight::Medium, s, 5);
                let bub_h = (lines.len().max(1) as f32) * line_h + pad_y * 2.0;
                items.push(BubbleItem {
                    is_user: false,
                    is_error: true,
                    is_typing: false,
                    lines,
                    bub_w: max_bub_w,
                    bub_h,
                });
            }

            let total_h: f32 = items.iter().map(|it| it.bub_h).sum::<f32>()
                + (items.len().saturating_sub(1) as f32) * msg_gap
                + 8.0;
            let max_scroll = (total_h - box_h).max(0.0);
            let scroll_up = vm.ai_scroll.clamp(0.0, max_scroll);

            // Start drawing from top if short, or anchored to bottom (+ scroll_up) if taller than viewport
            let mut cur_y = if total_h <= box_h {
                box_y + 4.0
            } else {
                box_y + box_h - total_h + scroll_up + 4.0
            };

            let last_ai_idx = items.iter().rposition(|it| !it.is_user && !it.is_error && !it.is_typing);

            for (idx, it) in items.iter().enumerate() {
                let by = cur_y;
                cur_y += it.bub_h + msg_gap;
                if by + it.bub_h <= box_y || by >= box_y + box_h {
                    continue;
                }
                let bx = if it.is_user { x + w - it.bub_w } else { x };
                let vis_top = by.max(box_y);
                let vis_bot = (by + it.bub_h).min(box_y + box_h);
                let vis_h = (vis_bot - vis_top).max(0.0);
                if vis_h < 6.0 {
                    continue;
                }

                let (bg, fg) = if it.is_user {
                    ((10, 132, 255, 224), C_PURE_WHITE)
                } else if it.is_error {
                    ((255, 69, 58, 36), C_RED)
                } else if it.is_typing {
                    ((255, 255, 255, 18), C_BLUE)
                } else {
                    ((255, 255, 255, 19), C_WHITE)
                };
                self.fill_rounded(pm, s, bx, vis_top, it.bub_w, vis_h, 13.0, bg);
                if !it.is_user && !it.is_error {
                    self.stroke_rounded(pm, s, bx + 0.5, vis_top + 0.5, it.bub_w - 1.0, vis_h - 1.0, 12.5, (255, 255, 255, 22), 0.6);
                }

                for (li, line) in it.lines.iter().enumerate() {
                    let ly = by + pad_y + (li as f32) * line_h + line_h * 0.48;
                    if ly < box_y + 7.0 || ly > box_y + box_h - 6.0 {
                        continue;
                    }
                    self.draw_text_tracked(
                        pm,
                        s,
                        line,
                        bx + pad_x,
                        ly,
                        it.bub_w - pad_x * 2.0,
                        fsz,
                        if it.is_typing || it.is_error { FontWeight::Medium } else { FontWeight::Regular },
                        0.0,
                        fg,
                        Align::Left,
                    );
                }

                // Compact Copy button next to the newest AI reply bubble (only when bubble has >=22px visible)
                if Some(idx) == last_ai_idx && vis_h >= 22.0 && bx + it.bub_w + 52.0 <= x + w + 2.0 {
                    let cy_btn = (vis_bot - 22.0).max(box_y + 2.0);
                    if cy_btn + 22.0 <= box_y + box_h {
                        self.draw_pill_btn(
                            pm,
                            s,
                            vm,
                            bx + it.bub_w + 6.0,
                            cy_btn,
                            46.0,
                            22.0,
                            if en { "Copy" } else { "Salin" },
                            false,
                            false,
                            Action::CopyAiAnswer,
                            hits,
                        );
                    }
                }
            }
        }

        // Bottom input bar
        let inp_y = y + h - 30.0;
        self.draw_text_field(
            pm,
            s,
            vm,
            x,
            inp_y,
            w - 70.0,
            28.0,
            &vm.ai_prompt,
            if en { "Ask AI anything… (Enter)" } else { "Tanya AI apa aja… (Enter)" },
            TextFieldId::AiPrompt,
            Action::FocusAiPrompt,
            hits,
        );
        self.draw_pill_btn(
            pm,
            s,
            vm,
            x + w - 62.0,
            inp_y,
            62.0,
            28.0,
            if en { "Ask" } else { "Kirim" },
            true,
            vm.ai_busy,
            Action::SendAiPrompt,
            hits,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_settings_tab(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        hits: &mut Vec<HitTarget>,
    ) {
        let en = vm.config.is_en();
        let ry = y + 2.0;
        let lbl_sz = 12.6;

        // Row 1: Style label + Theme cycle + Pill/Notch + ID/EN
        let r1_cy = ry + 16.0;
        self.draw_text_tracked(
            pm, s,
            if en { "Style" } else { "Gaya" },
            x + 4.0, r1_cy, 80.0, lbl_sz, FontWeight::Medium, -0.01, C_WHITE, Align::Left,
        );
        let theme_lbl = match vm.config.glass_theme.as_str() {
            "ambient" => "Ambient",
            "midnight" => "Midnight",
            "aurora" => "Aurora",
            _ => "Obsidian",
        };
        self.draw_pill_btn(
            pm, s, vm, x + w - 318.0, ry + 3.0, 102.0, 26.0, theme_lbl, false, false, Action::CycleGlassTheme, hits,
        );
        self.draw_segmented(
            pm, s, x + w - 208.0, ry + 2.0, 124.0, 28.0,
            &[
                ("Pill", if vm.config.notch_mode { Some(Action::ToggleShape) } else { None }),
                ("Notch", if !vm.config.notch_mode { Some(Action::ToggleShape) } else { None }),
            ],
            if vm.config.notch_mode { 1 } else { 0 },
            hits,
        );
        self.draw_segmented(
            pm, s, x + w - 76.0, ry + 2.0, 76.0, 28.0,
            &[
                ("ID", if en { Some(Action::ToggleLanguage) } else { None }),
                ("EN", if !en { Some(Action::ToggleLanguage) } else { None }),
            ],
            if en { 1 } else { 0 },
            hits,
        );

        let mut ry = ry + 38.0;
        self.fill_rect(pm, s, x + 4.0, ry - 1.0, w - 8.0, 1.0, C_HAIRLINE);

        // Compact 2x2 Quick Toggles Grid (remaining toggles live cleanly in Desktop App)
        let col_gap = 20.0;
        let col_w = (w - col_gap) * 0.5;
        let c1_x = x + 4.0;
        let c1_sw = x + col_w - 42.0;
        let c2_x = x + col_w + col_gap;
        let c2_sw = x + w - 44.0;

        let r2_cy = ry + 18.0;
        self.draw_text_tracked(
            pm, s,
            if en { "Auto-Lyrics" } else { "Lirik Otomatis" },
            c1_x, r2_cy, col_w - 56.0, lbl_sz, FontWeight::Medium, -0.01, C_WHITE, Align::Left,
        );
        self.draw_apple_switch_lg(pm, s, c1_sw, r2_cy - 12.0, vm.config.auto_lyrics, Action::ToggleAutoLyrics, hits);

        self.draw_text_tracked(
            pm, s,
            if en { "Translate" } else { "Terjemahan" },
            c2_x, r2_cy, col_w - 56.0, lbl_sz, FontWeight::Medium, -0.01, C_WHITE, Align::Left,
        );
        self.draw_apple_switch_lg(pm, s, c2_sw, r2_cy - 12.0, vm.config.lyrics_translate, Action::ToggleLyricsTranslate, hits);

        ry += 36.0;
        self.fill_rect(pm, s, x + 4.0, ry - 1.0, w - 8.0, 1.0, C_HAIRLINE);

        let r3_cy = ry + 18.0;
        self.draw_text_tracked(
            pm, s,
            if en { "Island HUD" } else { "HUD Island" },
            c1_x, r3_cy, col_w - 56.0, lbl_sz, FontWeight::Medium, -0.01, C_WHITE, Align::Left,
        );
        self.draw_apple_switch_lg(pm, s, c1_sw, r3_cy - 12.0, vm.config.hud_osd, Action::ToggleHudOsd, hits);

        self.draw_text_tracked(
            pm, s,
            if en { "Notifications" } else { "Notifikasi" },
            c2_x, r3_cy, col_w - 56.0, lbl_sz, FontWeight::Medium, -0.01, C_WHITE, Align::Left,
        );
        self.draw_apple_switch_lg(pm, s, c2_sw, r3_cy - 12.0, !vm.config.silent, Action::ToggleSilent, hits);

        ry += 36.0;
        self.fill_rect(pm, s, x + 4.0, ry - 1.0, w - 8.0, 1.0, C_HAIRLINE);

        let r3a_cy = ry + 18.0;
        self.draw_text_tracked(
            pm, s,
            if en { "Idle Clock" } else { "Jam saat Idle" },
            c1_x, r3a_cy, col_w - 56.0, lbl_sz, FontWeight::Medium, -0.01, C_WHITE, Align::Left,
        );
        self.draw_apple_switch_lg(pm, s, c1_sw, r3a_cy - 12.0, vm.config.show_clock_idle, Action::ToggleClockIdle, hits);

        self.draw_text_tracked(
            pm, s,
            if en { "PC App Alerts" } else { "Notif App PC" },
            c2_x, r3a_cy, col_w - 56.0, lbl_sz, FontWeight::Medium, -0.01, C_WHITE, Align::Left,
        );
        self.draw_apple_switch_lg(pm, s, c2_sw, r3a_cy - 12.0, vm.config.mirror_pc_notifications, Action::ToggleMirrorPcNotifs, hits);

        ry += 36.0;
        self.fill_rect(pm, s, x + 4.0, ry - 1.0, w - 8.0, 1.0, C_HAIRLINE);

        // Row 3b: Lyric Highlight Style (Line vs Karaoke sweep)
        let r3b_cy = ry + 18.0;
        self.draw_text_tracked(
            pm, s,
            if en { "Lyric Highlight" } else { "Gaya Lirik" },
            x + 4.0, r3b_cy, 150.0, lbl_sz, FontWeight::Medium, -0.01, C_WHITE, Align::Left,
        );
        self.draw_segmented(
            pm, s, x + w - 168.0, ry + 4.0, 168.0, 28.0,
            &[
                (if en { "Line" } else { "Baris" }, if vm.config.lyric_karaoke { Some(Action::ToggleLyricKaraoke) } else { None }),
                ("Karaoke", if !vm.config.lyric_karaoke { Some(Action::ToggleLyricKaraoke) } else { None }),
            ],
            if vm.config.lyric_karaoke { 1 } else { 0 },
            hits,
        );

        ry += 36.0;
        self.fill_rect(pm, s, x + 4.0, ry - 1.0, w - 8.0, 1.0, C_HAIRLINE);

        // Row 4: Version/Update + Monitor switcher
        let r4_cy = ry + 20.0;
        let mon_lbl = match vm.config.monitor_mode.as_str() {
            "cursor" => if en { "Cursor".into() } else { "Kursor".into() },
            "primary" => if en { "Primary".into() } else { "Utama".into() },
            n => format!("Mon {n}"),
        };
        self.draw_pill_btn(pm, s, vm, x + w - 206.0, ry + 7.0, 96.0, 26.0, &mon_lbl, false, false, Action::CycleMonitorMode, hits);

        match &vm.update_status {
            UpdateStatus::Idle => {
                let txt = format!("v{APP_VERSION} · GitHub");
                self.draw_text_tracked(pm, s, &txt, x + 4.0, r4_cy, w - 220.0, 12.4, FontWeight::Medium, -0.01, C_SECONDARY, Align::Left);
                self.draw_pill_btn(pm, s, vm, x + w - 102.0, ry + 7.0, 102.0, 26.0, if en { "Update" } else { "Cek Update" }, false, false, Action::CheckUpdate, hits);
            }
            UpdateStatus::Checking => {
                let txt = if en { "Checking…" } else { "Memeriksa…" };
                self.draw_text_tracked(pm, s, txt, x + 4.0, r4_cy, w - 220.0, 12.4, FontWeight::Medium, 0.0, C_WHITE, Align::Left);
            }
            UpdateStatus::UpToDate => {
                let txt = format!("v{APP_VERSION} · {}", if en { "Up to date" } else { "Terbaru" });
                self.draw_text_tracked(pm, s, &txt, x + 4.0, r4_cy, w - 220.0, 12.4, FontWeight::Medium, -0.01, C_WHITE, Align::Left);
                self.draw_pill_btn(pm, s, vm, x + w - 102.0, ry + 7.0, 102.0, 26.0, if en { "Recheck" } else { "Cek Lagi" }, false, false, Action::CheckUpdate, hits);
            }
            UpdateStatus::Available(info) => {
                let txt = format!("v{} {}", info.latest_version, if en { "ready" } else { "tersedia" });
                self.draw_text_tracked(pm, s, &txt, x + 4.0, r4_cy, w - 220.0, 12.6, FontWeight::Bold, -0.01, C_PURE_WHITE, Align::Left);
                if info.asset_url.is_some() {
                    self.draw_pill_btn(pm, s, vm, x + w - 102.0, ry + 7.0, 102.0, 26.0, if en { "Install" } else { "Update" }, true, false, Action::InstallUpdate, hits);
                } else {
                    self.draw_pill_btn(pm, s, vm, x + w - 102.0, ry + 7.0, 102.0, 26.0, if en { "Open" } else { "Buka" }, true, false, Action::OpenReleasePage, hits);
                }
            }
            UpdateStatus::Downloading(pct) => {
                let txt = if en { format!("Updating {pct}%") } else { format!("Mengunduh {pct}%") };
                self.draw_text_tracked(pm, s, &txt, x + 4.0, r4_cy, w - 220.0, 12.4, FontWeight::Medium, 0.0, C_PURE_WHITE, Align::Left);
            }
            UpdateStatus::Error(err) => {
                self.draw_text_tracked(pm, s, err, x + 4.0, r4_cy, w - 220.0, 11.8, FontWeight::Regular, 0.0, C_ORANGE, Align::Left);
                self.draw_pill_btn(pm, s, vm, x + w - 102.0, ry + 7.0, 102.0, 26.0, if en { "Retry" } else { "Coba Lagi" }, false, false, Action::CheckUpdate, hits);
            }
        }

        let fy = y + h - 28.0;
        let f_cy = fy + 13.0;
        let mut lx = x + 4.0;
        let links: [(&str, Action); 2] = [
            (if en { "All Settings" } else { "Semua" }, Action::OpenWebApp),
            (if en { "What's New" } else { "Panduan" }, Action::StartTour),
        ];
        for (idx, (lbl, act)) in links.into_iter().enumerate() {
            if idx > 0 {
                self.draw_text_tracked(pm, s, "·", lx + 2.0, f_cy, 10.0, 11.8, FontWeight::Regular, 0.0, (255, 255, 255, 56), Align::Center);
                lx += 14.0;
            }
            let tw = (self.measure_text_w(lbl, 11.8 * s, FontWeight::Medium, 0.0) / s).ceil() + 4.0;
            let hov = hit_check(self.local_hover, lx - 2.0, fy, tw + 4.0, 26.0);
            self.draw_text_tracked(pm, s, lbl, lx, f_cy, tw, 11.8, FontWeight::Medium, 0.0, if hov { C_PURE_WHITE } else { C_SECONDARY }, Align::Left);
            hits.push(HitTarget { x: lx - 2.0, y: fy, w: tw + 4.0, h: 26.0, action: act });
            lx += tw + 4.0;
        }

        // Prominent Star GitHub + Trakteer pills right in Island Settings footer
        let star_w = 104.0;
        let star_x = lx + 4.0;
        let s_hov = hit_check(self.local_hover, star_x, fy, star_w, 26.0);
        self.fill_rounded(
            pm, s, star_x, fy, star_w, 26.0, 13.0,
            if s_hov { (255, 214, 10, 62) } else { (255, 214, 10, 38) },
        );
        self.stroke_rounded(pm, s, star_x + 0.5, fy + 0.5, star_w - 1.0, 25.0, 12.5, (255, 214, 10, 110), 0.7);
        self.draw_text_tracked(
            pm, s, "★ Star GitHub", star_x, f_cy, star_w, 11.4, FontWeight::Bold, -0.01, (255, 232, 128, 255), Align::Center,
        );
        hits.push(HitTarget { x: star_x, y: fy, w: star_w, h: 26.0, action: Action::OpenGithub });

        let sup_w = 96.0;
        let sup_x = star_x + star_w + 7.0;
        let t_hov = hit_check(self.local_hover, sup_x, fy, sup_w, 26.0);
        self.fill_rounded(
            pm, s, sup_x, fy, sup_w, 26.0, 13.0,
            if t_hov { (255, 118, 64, 245) } else { (245, 96, 48, 230) },
        );
        self.draw_text_tracked(
            pm, s, if en { "Support ♥" } else { "Trakteer ♥" }, sup_x, f_cy, sup_w, 11.4, FontWeight::Bold, -0.01, C_PURE_WHITE, Align::Center,
        );
        hits.push(HitTarget { x: sup_x, y: fy, w: sup_w, h: 26.0, action: Action::OpenSupport });

        let quit_lbl = if en { "Quit" } else { "Keluar" };
        let qw = (self.measure_text_w(quit_lbl, 12.6 * s, FontWeight::Medium, 0.0) / s).ceil() + 14.0;
        let qx = x + w - qw;
        let q_hov = hit_check(self.local_hover, qx, fy - 2.0, qw, 26.0);
        if q_hov {
            self.fill_rounded(pm, s, qx, fy - 1.0, qw, 25.0, 12.5, (255, 69, 58, 36));
        }
        self.draw_text_tracked(pm, s, quit_lbl, qx, f_cy, qw, 12.6, FontWeight::Medium, 0.0, if q_hov { (255, 115, 108, 255) } else { (255, 95, 88, 215) }, Align::Center);
        hits.push(HitTarget { x: qx, y: fy - 2.0, w: qw, h: 26.0, action: Action::Quit });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pill_btn(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        _vm: &IslandViewModel,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        label: &str,
        primary: bool,
        active: bool,
        action: Action,
        hits: &mut Vec<HitTarget>,
    ) {
        let hov = hit_check(self.local_hover, x, y, w, h);
        let bg = if primary {
            if hov { (235, 235, 238, 255) } else { C_PURE_WHITE }
        } else if active {
            if hov { (255, 255, 255, 48) } else { (255, 255, 255, 36) }
        } else if hov {
            C_SURFACE_HOVER
        } else {
            C_SURFACE
        };
        let fg = if primary { C_BLACK } else { C_PURE_WHITE };
        let r = h * 0.5;
        self.fill_rounded(pm, s, x, y, w, h, r, bg);
        self.draw_text_tracked(
            pm,
            s,
            label,
            x + 8.0,
            y + h * 0.5,
            w - 16.0,
            12.0,
            if primary { FontWeight::Bold } else { FontWeight::Medium },
            -0.01,
            fg,
            Align::Center,
        );
        hits.push(HitTarget { x, y, w, h, action });
    }

    /// Crisp Apple-style vector file-type icon (PDF, Word, Sheet, Slide, Image, Audio, Video, Zip, Code, Generic).
    fn draw_file_type_icon(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        cx: f32,
        cy: f32,
        h_size: f32,
        kind: FileIconKind,
        show_badge: bool,
    ) {
        let is_photo = matches!(kind, FileIconKind::Image | FileIconKind::ImagePng | FileIconKind::ImageWebp);
        let is_tile = matches!(kind, FileIconKind::Audio | FileIconKind::Video | FileIconKind::Archive);

        if matches!(kind, FileIconKind::MergePdf) {
            // Two overlapping mini red PDF sheets
            let w1 = h_size * 0.72;
            let h1 = h_size * 0.86;
            let ox = h_size * 0.14;
            let oy = h_size * 0.10;
            self.fill_rounded(pm, s, cx - w1 * 0.5 - ox, cy - h1 * 0.5 - oy, w1, h1, 2.2, (255, 69, 58, 145));
            self.fill_rounded(pm, s, cx - w1 * 0.5 + ox, cy - h1 * 0.5 + oy, w1, h1, 2.2, (255, 69, 58, 245));
            // Crisp white horizontal doc lines on front sheet
            let lx = cx - w1 * 0.28 + ox;
            let lw = w1 * 0.56;
            self.fill_rounded(pm, s, lx, cy - h1 * 0.08 + oy, lw, 1.35, 0.65, (255, 255, 255, 235));
            self.fill_rounded(pm, s, lx, cy + h1 * 0.16 + oy, lw * 0.72, 1.35, 0.65, (255, 255, 255, 195));
            return;
        }

        if is_photo {
            let w = h_size * 0.96;
            let h = h_size * 0.86;
            let x = cx - w * 0.5;
            let y = cy - h * 0.5;
            let r = (h * 0.22).max(2.4);
            let bg = match kind {
                FileIconKind::ImagePng => (50, 173, 230, 235),   // Apple Cyan
                FileIconKind::ImageWebp => (94, 92, 230, 235),   // Apple Indigo
                _ => (191, 90, 242, 235),                        // Apple Purple
            };
            self.fill_rounded(pm, s, x, y, w, h, r, bg);
            // Crisp white sun dot
            self.fill_circle(pm, s, x + w * 0.30, y + h * 0.32, (h * 0.11).max(1.25), (255, 255, 255, 240));
            // Crisp twin mountain peaks
            let mut pb = PathBuilder::new();
            pb.move_to((x + w * 0.14) * s, (y + h * 0.82) * s);
            pb.line_to((x + w * 0.42) * s, (y + h * 0.46) * s);
            pb.line_to((x + w * 0.60) * s, (y + h * 0.66) * s);
            pb.line_to((x + w * 0.72) * s, (y + h * 0.52) * s);
            pb.line_to((x + w * 0.88) * s, (y + h * 0.82) * s);
            pb.close();
            if let Some(path) = pb.finish() {
                let mut paint = Paint::default();
                paint.set_color_rgba8(255, 255, 255, 230);
                paint.anti_alias = true;
                pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
            }
            return;
        }

        if is_tile {
            let w = h_size * 0.88;
            let h = h_size * 0.88;
            let x = cx - w * 0.5;
            let y = cy - h * 0.5;
            let r = (h * 0.24).max(2.6);
            let (bg, icon_name) = match kind {
                FileIconKind::Audio => ((255, 55, 95, 235), "music"),
                FileIconKind::Video => ((94, 92, 230, 235), "play"),
                _ => ((255, 159, 10, 235), "save"),
            };
            self.fill_rounded(pm, s, x, y, w, h, r, bg);
            if matches!(kind, FileIconKind::Archive) && show_badge {
                self.draw_text_tracked(
                    pm,
                    s,
                    "ZIP",
                    x,
                    cy,
                    w,
                    (h * 0.34).clamp(6.8, 8.6),
                    FontWeight::Bold,
                    0.02,
                    C_PURE_WHITE,
                    Align::Center,
                );
            } else {
                self.draw_icon(pm, s, icon_name, cx, cy, h * 0.44, C_PURE_WHITE);
            }
            return;
        }

        // Folded-corner document silhouette (PDF, Word, Sheet, Slide, Code, Generic)
        let w = h_size * 0.80;
        let h = h_size;
        let x = cx - w * 0.5;
        let y = cy - h * 0.5;
        let fold = (w * 0.32).max(3.2);
        let (accent, badge_lbl) = match kind {
            FileIconKind::Pdf => ((255, 69, 58, 245), "PDF"),      // Apple Red
            FileIconKind::Word => ((10, 132, 255, 245), "DOC"),    // Apple Blue
            FileIconKind::Sheet => ((48, 209, 88, 245), "XLS"),    // Apple Green
            FileIconKind::Slide => ((255, 159, 10, 245), "PPT"),   // Apple Orange
            FileIconKind::Code => ((100, 210, 255, 235), "TXT"),   // Apple Teal
            _ => ((142, 142, 147, 225), "FILE"),                   // Neutral Slate
        };

        // Main folded page body
        let mut pb = PathBuilder::new();
        pb.move_to(x * s, (y + 2.0) * s);
        pb.quad_to(x * s, y * s, (x + 2.0) * s, y * s);
        pb.line_to((x + w - fold) * s, y * s);
        pb.line_to((x + w) * s, (y + fold) * s);
        pb.line_to((x + w) * s, (y + h - 2.0) * s);
        pb.quad_to((x + w) * s, (y + h) * s, (x + w - 2.0) * s, (y + h) * s);
        pb.line_to((x + 2.0) * s, (y + h) * s);
        pb.quad_to(x * s, (y + h) * s, x * s, (y + h - 2.0) * s);
        pb.close();
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color_rgba8(accent.0, accent.1, accent.2, accent.3);
            paint.anti_alias = true;
            pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }

        // Folded corner dog-ear highlight
        let mut fp = PathBuilder::new();
        fp.move_to((x + w - fold) * s, y * s);
        fp.line_to((x + w - fold) * s, (y + fold) * s);
        fp.line_to((x + w) * s, (y + fold) * s);
        fp.close();
        if let Some(path) = fp.finish() {
            let mut paint = Paint::default();
            paint.set_color_rgba8(255, 255, 255, 115);
            paint.anti_alias = true;
            pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }

        if show_badge && h_size >= 20.0 {
            // Clean frosted-white bottom band with bold extension text ("PDF", "DOC", etc.)
            let fsz = if badge_lbl.len() >= 4 { 6.2 } else { 7.0 };
            self.draw_text_tracked(
                pm,
                s,
                badge_lbl,
                x,
                y + h * 0.68,
                w,
                fsz,
                FontWeight::Bold,
                0.02,
                C_PURE_WHITE,
                Align::Center,
            );
        } else {
            // Compact button icon: crisp white micro document lines
            let lx = x + w * 0.20;
            let lw = w * 0.60;
            let lh = (h * 0.095).max(1.2);
            self.fill_rounded(pm, s, lx, y + h * 0.50, lw, lh, lh * 0.5, (255, 255, 255, 235));
            self.fill_rounded(pm, s, lx, y + h * 0.70, lw * 0.68, lh, lh * 0.5, (255, 255, 255, 195));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_file_tool_btn(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        icon: FileIconKind,
        label: &str,
        primary: bool,
        active: bool,
        action: Action,
        hits: &mut Vec<HitTarget>,
    ) {
        let hov = hit_check(self.local_hover, x, y, w, h);
        let bg = if primary {
            if hov { (255, 255, 255, 235) } else { C_PURE_WHITE }
        } else if active {
            if hov { (255, 255, 255, 48) } else { (255, 255, 255, 36) }
        } else if hov {
            C_SURFACE_HOVER
        } else {
            C_SURFACE
        };
        let fg = if primary { (14, 14, 16, 255) } else { C_PURE_WHITE };
        self.fill_rounded(pm, s, x, y, w, h, h * 0.5, bg);

        let fsz = 11.4;
        let icon_h = 13.0;
        let icon_w = 12.5;
        let gap = 5.0;
        let tw = self.measure_text_w(label, fsz * s, FontWeight::Medium, -0.01) / s;
        let total = icon_w + gap + tw;
        let start_x = x + ((w - total) * 0.5).max(6.0);
        let cy = y + h * 0.5;

        self.draw_file_type_icon(pm, s, start_x + icon_w * 0.5, cy, icon_h, icon, false);
        self.draw_text_tracked(
            pm,
            s,
            label,
            start_x + icon_w + gap,
            cy,
            (w - (start_x - x) - icon_w - gap - 4.0).max(20.0),
            fsz,
            FontWeight::Medium,
            -0.01,
            fg,
            Align::Left,
        );

        hits.push(HitTarget { x, y, w, h, action });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_convert_arrow_btn(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        left_icon: FileIconKind,
        left_lbl: &str,
        right_icon: FileIconKind,
        right_lbl: &str,
        active: bool,
        action: Action,
        hits: &mut Vec<HitTarget>,
    ) {
        let hov = hit_check(self.local_hover, x, y, w, h);
        let bg = if active {
            if hov { (255, 255, 255, 48) } else { (255, 255, 255, 36) }
        } else if hov {
            C_SURFACE_HOVER
        } else {
            C_SURFACE
        };
        self.fill_rounded(pm, s, x, y, w, h, h * 0.5, bg);

        let fsz = 11.2;
        let lw = self.measure_text_w(left_lbl, fsz * s, FontWeight::Medium, -0.01) / s;
        let rw = self.measure_text_w(right_lbl, fsz * s, FontWeight::Medium, -0.01) / s;
        let icon_h = 12.0;
        let icon_w = 10.5;
        let igap = 3.0;
        let arrow_w = 8.0;
        let pad = 3.5;
        let full_w = icon_w + igap + lw + pad + arrow_w + pad + icon_w + igap + rw;
        let show_both = full_w <= w - 8.0;
        let total = if show_both {
            full_w
        } else {
            icon_w + igap + lw + pad + arrow_w + pad + rw
        };
        let mut cur_x = x + ((w - total) * 0.5).max(5.0);
        let cy = y + h * 0.5;

        self.draw_file_type_icon(pm, s, cur_x + icon_w * 0.5, cy, icon_h, left_icon, false);
        cur_x += icon_w + igap;

        self.draw_text_tracked(
            pm,
            s,
            left_lbl,
            cur_x,
            cy,
            lw + 4.0,
            fsz,
            FontWeight::Medium,
            -0.01,
            C_PURE_WHITE,
            Align::Left,
        );
        cur_x += lw + pad;

        // Crisp anti-aliased vector right arrow (replaces ugly ASCII "->")
        let ax0 = cur_x;
        let ax1 = ax0 + arrow_w;
        let mut pb = PathBuilder::new();
        pb.move_to(ax0 * s, cy * s);
        pb.line_to(ax1 * s, cy * s);
        pb.move_to((ax1 - 3.0) * s, (cy - 2.6) * s);
        pb.line_to(ax1 * s, cy * s);
        pb.line_to((ax1 - 3.0) * s, (cy + 2.6) * s);
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color_rgba8(255, 255, 255, if hov { 235 } else { 175 });
            paint.anti_alias = true;
            let stroke = Stroke {
                width: 1.3 * s,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
        cur_x = ax1 + pad;

        if show_both {
            self.draw_file_type_icon(pm, s, cur_x + icon_w * 0.5, cy, icon_h, right_icon, false);
            cur_x += icon_w + igap;
        }

        self.draw_text_tracked(
            pm,
            s,
            right_lbl,
            cur_x,
            cy,
            rw + 4.0,
            fsz,
            FontWeight::Medium,
            -0.01,
            C_PURE_WHITE,
            Align::Left,
        );

        hits.push(HitTarget { x, y, w, h, action });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_ghost_icon_btn(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        x: f32,
        y: f32,
        size: f32,
        icon: &str,
        icon_sz: f32,
        active: bool,
        col_override: Option<(u8, u8, u8, u8)>,
        action: Action,
        hits: &mut Vec<HitTarget>,
    ) {
        let hov = hit_check(self.local_hover, x, y, size, size);
        if active {
            self.fill_circle(pm, s, x + size * 0.5, y + size * 0.5, size * 0.5, (255, 255, 255, 34));
        } else if hov {
            self.fill_circle(pm, s, x + size * 0.5, y + size * 0.5, size * 0.5, (255, 255, 255, 24));
        }
        let fg = if active || hov {
            C_PURE_WHITE
        } else {
            col_override.unwrap_or(C_SECONDARY)
        };
        self.draw_icon(pm, s, icon, x + size * 0.5, y + size * 0.5, icon_sz, fg);
        hits.push(HitTarget { x, y, w: size, h: size, action });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_segmented(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        items: &[(&str, Option<Action>)],
        selected: usize,
        hits: &mut Vec<HitTarget>,
    ) {
        if items.is_empty() {
            return;
        }
        let r = 8.5;
        self.fill_rounded(pm, s, x, y, w, h, r, (255, 255, 255, 16));
        let inset = 2.2;
        let seg_w = (w - inset * 2.0) / (items.len() as f32);
        let seg_h = h - inset * 2.0;
        for (i, (label, act)) in items.iter().enumerate() {
            let sx = x + inset + (i as f32) * seg_w;
            let sy = y + inset;
            let is_sel = i == selected;
            let hov = hit_check(self.local_hover, sx, sy, seg_w, seg_h);
            if is_sel {
                self.fill_rounded(pm, s, sx, sy, seg_w, seg_h, 6.5, (255, 255, 255, 42));
                self.stroke_rounded(pm, s, sx + 0.5, sy + 0.5, seg_w - 1.0, seg_h - 1.0, 6.0, (255, 255, 255, 26), 0.7);
            } else if hov && act.is_some() {
                self.fill_rounded(pm, s, sx, sy, seg_w, seg_h, 6.5, (255, 255, 255, 14));
            }
            let fg = if is_sel {
                C_PURE_WHITE
            } else if hov {
                C_WHITE
            } else {
                C_SECONDARY
            };
            self.draw_text_tracked(
                pm,
                s,
                label,
                sx + 2.0,
                sy + seg_h * 0.5,
                seg_w - 4.0,
                11.4,
                FontWeight::Medium,
                -0.01,
                fg,
                Align::Center,
            );
            if let Some(a) = act {
                hits.push(HitTarget { x: sx, y: sy, w: seg_w, h: seg_h, action: a.clone() });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_apple_switch_lg(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        x: f32,
        y: f32,
        on: bool,
        action: Action,
        hits: &mut Vec<HitTarget>,
    ) {
        let w = 42.0;
        let h = 24.0;
        let hov = hit_check(self.local_hover, x - 3.0, y - 3.0, w + 6.0, h + 6.0);
        let track = if on {
            if hov { (245, 245, 248, 255) } else { C_PURE_WHITE }
        } else if hov {
            (74, 74, 82, 255)
        } else {
            (52, 52, 58, 255)
        };
        self.fill_rounded(pm, s, x, y, w, h, h * 0.5, track);
        let knob_cx = if on { x + w - 12.0 } else { x + 12.0 };
        let knob_cy = y + h * 0.5;
        let knob_col = if on { (14, 14, 16, 255) } else { (235, 235, 240, 255) };
        self.fill_circle(pm, s, knob_cx, knob_cy, 9.2, knob_col);
        hits.push(HitTarget { x: x - 3.0, y: y - 3.0, w: w + 6.0, h: h + 6.0, action });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_apple_switch(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        x: f32,
        y: f32,
        on: bool,
        action: Action,
        hits: &mut Vec<HitTarget>,
    ) {
        let w = 36.0;
        let h = 20.0;
        let hov = hit_check(self.local_hover, x - 2.0, y - 2.0, w + 4.0, h + 4.0);
        let track = if on {
            if hov { (245, 245, 248, 255) } else { C_PURE_WHITE }
        } else if hov {
            (74, 74, 82, 255)
        } else {
            (52, 52, 58, 255)
        };
        self.fill_rounded(pm, s, x, y, w, h, h * 0.5, track);
        let knob_cx = if on { x + w - 10.0 } else { x + 10.0 };
        let knob_cy = y + h * 0.5;
        let knob_col = if on { (14, 14, 16, 255) } else { (235, 235, 240, 255) };
        self.fill_circle(pm, s, knob_cx, knob_cy, 7.6, knob_col);
        hits.push(HitTarget { x: x - 2.0, y: y - 2.0, w: w + 4.0, h: h + 4.0, action });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_waveform(&self, pm: &mut Pixmap, s: f32, x: f32, cy: f32, phase: f32, playing: bool, accent: (u8, u8, u8)) {
        self.draw_waveform_scaled(pm, s, x, cy, phase, playing, accent, 1.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_micro_waveform(&self, pm: &mut Pixmap, s: f32, x: f32, cy: f32, phase: f32, playing: bool, accent: (u8, u8, u8)) {
        let offsets = [0.4f32, 1.85, 3.3, 4.9];
        let env = [0.68f32, 1.0, 0.88, 0.62];
        let pitch = 3.0;
        let bw = 1.5;
        for i in 0..4 {
            let bh = if playing {
                2.2 + 5.0 * env[i] * (0.24 + 0.76 * (phase * 1.2 + offsets[i]).sin().abs())
            } else {
                2.2
            };
            let t = i as f32 / 3.0;
            let r = (accent.0 as f32 * (1.0 - 0.14 * t) + 255.0 * 0.14 * t).min(255.0) as u8;
            let g = (accent.1 as f32 * (0.88 + 0.12 * t)).min(255.0) as u8;
            let b = (accent.2 as f32 * (1.0 - 0.16 * (1.0 - t)) + 230.0 * 0.16 * (1.0 - t)).min(255.0) as u8;
            self.fill_rounded(pm, s, x + (i as f32) * pitch, cy - bh * 0.5, bw, bh, bw * 0.5, (r, g, b, 248));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_waveform_scaled(&self, pm: &mut Pixmap, s: f32, x: f32, cy: f32, phase: f32, playing: bool, accent: (u8, u8, u8), sc: f32) {
        let offsets = [0.3f32, 1.4, 2.55, 3.65, 4.8, 5.9];
        let env = [0.55f32, 0.92, 1.0, 0.78, 0.95, 0.52];
        let pitch = 3.8 * sc;
        let bw = (2.2 * sc).max(1.7);
        for i in 0..6 {
            let bh = if playing {
                (2.8 + 13.0 * env[i] * (0.24 + 0.76 * (phase * 1.15 + offsets[i]).sin().abs())) * sc
            } else {
                2.8 * sc
            };
            let t = i as f32 / 5.0;
            let r = (accent.0 as f32 * (1.0 - 0.14 * t) + 255.0 * 0.14 * t).min(255.0) as u8;
            let g = (accent.1 as f32 * (0.88 + 0.12 * t)).min(255.0) as u8;
            let b = (accent.2 as f32 * (1.0 - 0.16 * (1.0 - t)) + 230.0 * 0.16 * (1.0 - t)).min(255.0) as u8;
            self.fill_rounded(pm, s, x + (i as f32) * pitch, cy - bh * 0.5, bw, bh, bw * 0.5, (r, g, b, 248));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_field(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        vm: &IslandViewModel,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        value: &str,
        placeholder: &str,
        field_id: TextFieldId,
        action: Action,
        hits: &mut Vec<HitTarget>,
    ) {
        let focused = vm.focused_field == Some(field_id);
        self.fill_rounded(pm, s, x, y, w, h, 9.0, C_SURFACE_SOFT);
        let border = if focused { (255, 255, 255, 130) } else { C_HAIRLINE };
        self.stroke_rounded(pm, s, x + 0.5, y + 0.5, w - 1.0, h - 1.0, 8.5, border, 1.0);
        let (txt, col) = if value.is_empty() {
            (placeholder, C_MUTED)
        } else {
            (value, C_WHITE)
        };
        let shown = if focused {
            format!("{value}|")
        } else {
            txt.to_string()
        };
        let shown_col = if focused && value.is_empty() { C_WHITE } else { col };
        self.draw_text_tracked(pm, s, &shown, x + 9.0, y + h * 0.5, w - 18.0, 12.0, FontWeight::Regular, 0.0, shown_col, Align::Left);
        hits.push(HitTarget { x, y, w, h, action });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_icon(&self, pm: &mut Pixmap, s: f32, name: &str, cx: f32, cy: f32, size: f32, col: (u8, u8, u8, u8)) {
        let r = size * 0.5;
        let sw = (size * 0.13).max(1.35);
        match name {
            "focus" => {
                self.stroke_circle(pm, s, cx, cy + 0.8, r * 0.76, col, sw);
                self.draw_line(pm, s, cx, cy + 0.8, cx, cy - r * 0.34, col, sw);
                self.draw_line(pm, s, cx, cy + 0.8, cx + r * 0.36, cy + 0.8, col, sw);
                self.draw_line(pm, s, cx - r * 0.28, cy - r * 0.9, cx + r * 0.28, cy - r * 0.9, col, sw);
            }
            "transfer" => {
                self.draw_line(pm, s, cx - r * 0.55, cy - r * 0.25, cx + r * 0.55, cy - r * 0.25, col, sw);
                self.draw_line(pm, s, cx + r * 0.2, cy - r * 0.62, cx + r * 0.58, cy - r * 0.25, col, sw);
                self.draw_line(pm, s, cx + r * 0.2, cy + r * 0.12, cx + r * 0.58, cy - r * 0.25, col, sw);
                self.draw_line(pm, s, cx + r * 0.55, cy + r * 0.35, cx - r * 0.55, cy + r * 0.35, col, sw);
                self.draw_line(pm, s, cx - r * 0.2, cy - r * 0.02, cx - r * 0.58, cy + r * 0.35, col, sw);
                self.draw_line(pm, s, cx - r * 0.2, cy + r * 0.72, cx - r * 0.58, cy + r * 0.35, col, sw);
            }
            "music" => {
                self.fill_circle(pm, s, cx - r * 0.38, cy + r * 0.44, r * 0.25, col);
                self.fill_circle(pm, s, cx + r * 0.36, cy + r * 0.31, r * 0.25, col);
                self.draw_line(pm, s, cx - r * 0.16, cy + r * 0.42, cx - r * 0.16, cy - r * 0.54, col, sw);
                self.draw_line(pm, s, cx + r * 0.58, cy + r * 0.28, cx + r * 0.58, cy - r * 0.7, col, sw);
                self.draw_line(pm, s, cx - r * 0.16, cy - r * 0.54, cx + r * 0.58, cy - r * 0.7, col, sw * 1.25);
            }
            "capture" | "screen" => {
                self.stroke_rounded(pm, s, cx - r * 0.78, cy - r * 0.56, r * 1.56, r * 1.12, 2.4, col, sw);
                self.draw_line(pm, s, cx - r * 0.32, cy + r * 0.82, cx + r * 0.32, cy + r * 0.82, col, sw);
            }
            "crop" => {
                self.draw_line(pm, s, cx - r * 0.48, cy - r * 0.82, cx - r * 0.48, cy + r * 0.48, col, sw);
                self.draw_line(pm, s, cx - r * 0.48, cy + r * 0.48, cx + r * 0.82, cy + r * 0.48, col, sw);
                self.draw_line(pm, s, cx - r * 0.82, cy - r * 0.48, cx + r * 0.48, cy - r * 0.48, col, sw);
                self.draw_line(pm, s, cx + r * 0.48, cy - r * 0.48, cx + r * 0.48, cy + r * 0.82, col, sw);
            }
            "record" => {
                self.stroke_circle(pm, s, cx, cy, r * 0.78, col, sw);
                self.fill_circle(pm, s, cx, cy, r * 0.38, C_RED);
            }
            "controls" => {
                self.draw_line(pm, s, cx - r * 0.75, cy - r * 0.35, cx + r * 0.75, cy - r * 0.35, col, sw);
                self.fill_circle(pm, s, cx - r * 0.2, cy - r * 0.35, r * 0.24, col);
                self.draw_line(pm, s, cx - r * 0.75, cy + r * 0.35, cx + r * 0.75, cy + r * 0.35, col, sw);
                self.fill_circle(pm, s, cx + r * 0.25, cy + r * 0.35, r * 0.24, col);
            }
            "settings" => {
                self.stroke_circle(pm, s, cx, cy, r * 0.48, col, sw);
                for i in 0..6 {
                    let a = (i as f32 * 60.0).to_radians();
                    self.draw_line(
                        pm, s,
                        cx + r * 0.56 * a.cos(), cy + r * 0.56 * a.sin(),
                        cx + r * 0.86 * a.cos(), cy + r * 0.86 * a.sin(),
                        col, sw * 1.1,
                    );
                }
            }
            "sparkle" => {
                // Crisp 4-point Apple Intelligence sparkle + companion mini star
                let mut pb = PathBuilder::new();
                let sx = (cx - r * 0.10) * s;
                let sy = (cy + r * 0.06) * s;
                let sr = r * 0.78 * s;
                let ir = sr * 0.24;
                pb.move_to(sx, sy - sr);
                pb.quad_to(sx + ir * 0.5, sy - ir * 0.5, sx + sr, sy);
                pb.quad_to(sx + ir * 0.5, sy + ir * 0.5, sx, sy + sr);
                pb.quad_to(sx - ir * 0.5, sy + ir * 0.5, sx - sr, sy);
                pb.quad_to(sx - ir * 0.5, sy - ir * 0.5, sx, sy - sr);
                pb.close();
                if let Some(path) = pb.finish() {
                    let mut paint = Paint::default();
                    paint.set_color_rgba8(col.0, col.1, col.2, col.3);
                    paint.anti_alias = true;
                    pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
                }
                let mx = (cx + r * 0.62) * s;
                let my = (cy - r * 0.58) * s;
                let mr = r * 0.30 * s;
                let mut pb2 = PathBuilder::new();
                pb2.move_to(mx, my - mr);
                pb2.line_to(mx + mr * 0.28, my - mr * 0.28);
                pb2.line_to(mx + mr, my);
                pb2.line_to(mx + mr * 0.28, my + mr * 0.28);
                pb2.line_to(mx, my + mr);
                pb2.line_to(mx - mr * 0.28, my + mr * 0.28);
                pb2.line_to(mx - mr, my);
                pb2.line_to(mx - mr * 0.28, my - mr * 0.28);
                pb2.close();
                if let Some(path2) = pb2.finish() {
                    let mut paint = Paint::default();
                    paint.set_color_rgba8(col.0, col.1, col.2, col.3);
                    paint.anti_alias = true;
                    pm.fill_path(&path2, &paint, FillRule::Winding, Transform::identity(), None);
                }
            }
            "external" => {
                self.stroke_rounded(pm, s, cx - r * 0.72, cy - r * 0.42, r * 1.15, r * 1.15, 2.0, col, sw);
                self.draw_line(pm, s, cx - r * 0.05, cy + r * 0.05, cx + r * 0.72, cy - r * 0.72, col, sw);
                self.draw_line(pm, s, cx + r * 0.24, cy - r * 0.72, cx + r * 0.72, cy - r * 0.72, col, sw);
                self.draw_line(pm, s, cx + r * 0.72, cy - r * 0.72, cx + r * 0.72, cy - r * 0.24, col, sw);
            }
            "pin" => {
                self.fill_circle(pm, s, cx, cy - r * 0.25, r * 0.34, col);
                self.draw_line(pm, s, cx, cy + r * 0.1, cx, cy + r * 0.78, col, sw);
            }
            "up" => {
                self.draw_line(pm, s, cx - r * 0.52, cy + r * 0.2, cx, cy - r * 0.32, col, sw);
                self.draw_line(pm, s, cx, cy - r * 0.32, cx + r * 0.52, cy + r * 0.2, col, sw);
            }
            "play" => {
                let mut pb = PathBuilder::new();
                pb.move_to((cx - r * 0.34) * s, (cy - r * 0.56) * s);
                pb.line_to((cx + r * 0.62) * s, cy * s);
                pb.line_to((cx - r * 0.34) * s, (cy + r * 0.56) * s);
                pb.close();
                if let Some(p) = pb.finish() {
                    fill_path(pm, &p, col);
                    stroke_path(pm, &p, col, (r * 0.24).max(2.0) * s);
                }
            }
            "pause" => {
                let bw = r * 0.40;
                let bh = r * 1.24;
                self.fill_rounded(pm, s, cx - r * 0.56, cy - bh * 0.5, bw, bh, bw * 0.42, col);
                self.fill_rounded(pm, s, cx + r * 0.16, cy - bh * 0.5, bw, bh, bw * 0.42, col);
            }
            "prev" => {
                let rw = (r * 0.22).max(1.8) * s;
                let mut pb1 = PathBuilder::new();
                pb1.move_to((cx - r * 0.08) * s, (cy - r * 0.46) * s);
                pb1.line_to((cx - r * 0.80) * s, cy * s);
                pb1.line_to((cx - r * 0.08) * s, (cy + r * 0.46) * s);
                pb1.close();
                if let Some(p) = pb1.finish() {
                    fill_path(pm, &p, col);
                    stroke_path(pm, &p, col, rw);
                }
                let mut pb2 = PathBuilder::new();
                pb2.move_to((cx + r * 0.78) * s, (cy - r * 0.46) * s);
                pb2.line_to((cx + r * 0.06) * s, cy * s);
                pb2.line_to((cx + r * 0.78) * s, (cy + r * 0.46) * s);
                pb2.close();
                if let Some(p) = pb2.finish() {
                    fill_path(pm, &p, col);
                    stroke_path(pm, &p, col, rw);
                }
            }
            "next" => {
                let rw = (r * 0.22).max(1.8) * s;
                let mut pb1 = PathBuilder::new();
                pb1.move_to((cx - r * 0.78) * s, (cy - r * 0.46) * s);
                pb1.line_to((cx - r * 0.06) * s, cy * s);
                pb1.line_to((cx - r * 0.78) * s, (cy + r * 0.46) * s);
                pb1.close();
                if let Some(p) = pb1.finish() {
                    fill_path(pm, &p, col);
                    stroke_path(pm, &p, col, rw);
                }
                let mut pb2 = PathBuilder::new();
                pb2.move_to((cx + r * 0.08) * s, (cy - r * 0.46) * s);
                pb2.line_to((cx + r * 0.80) * s, cy * s);
                pb2.line_to((cx + r * 0.08) * s, (cy + r * 0.46) * s);
                pb2.close();
                if let Some(p) = pb2.finish() {
                    fill_path(pm, &p, col);
                    stroke_path(pm, &p, col, rw);
                }
            }
            "quote" => {
                self.stroke_rounded(pm, s, cx - r * 0.76, cy - r * 0.66, r * 1.52, r * 1.12, r * 0.36, col, sw);
                self.draw_line(pm, s, cx - r * 0.34, cy - r * 0.24, cx + r * 0.34, cy - r * 0.24, col, sw * 0.9);
                self.draw_line(pm, s, cx - r * 0.34, cy + r * 0.06, cx + r * 0.14, cy + r * 0.06, col, sw * 0.9);
                self.draw_line(pm, s, cx - r * 0.22, cy + r * 0.46, cx - r * 0.42, cy + r * 0.76, col, sw);
            }
            "more" => {
                let dr = (r * 0.20).max(1.3);
                self.fill_circle(pm, s, cx - r * 0.56, cy, dr, col);
                self.fill_circle(pm, s, cx, cy, dr, col);
                self.fill_circle(pm, s, cx + r * 0.56, cy, dr, col);
            }
            "reset" => {
                self.draw_arc(pm, s, cx, cy, r * 0.68, -45.0, 290.0, col, sw);
                self.draw_line(pm, s, cx + r * 0.36, cy - r * 0.72, cx + r * 0.55, cy - r * 0.32, col, sw);
                self.draw_line(pm, s, cx + r * 0.15, cy - r * 0.36, cx + r * 0.55, cy - r * 0.32, col, sw);
            }
            "plus" => {
                self.draw_line(pm, s, cx - r * 0.55, cy, cx + r * 0.55, cy, col, sw);
                self.draw_line(pm, s, cx, cy - r * 0.55, cx, cy + r * 0.55, col, sw);
            }
            "minus" => {
                self.draw_line(pm, s, cx - r * 0.55, cy, cx + r * 0.55, cy, col, sw);
            }
            "check" => {
                self.draw_line(pm, s, cx - r * 0.52, cy + r * 0.04, cx - r * 0.1, cy + r * 0.46, col, sw * 1.15);
                self.draw_line(pm, s, cx - r * 0.1, cy + r * 0.46, cx + r * 0.58, cy - r * 0.42, col, sw * 1.15);
            }
            "close" => {
                self.draw_line(pm, s, cx - r * 0.55, cy - r * 0.55, cx + r * 0.55, cy + r * 0.55, col, sw);
                self.draw_line(pm, s, cx + r * 0.55, cy - r * 0.55, cx - r * 0.55, cy + r * 0.55, col, sw);
            }
            "copy" => {
                self.stroke_rounded(pm, s, cx - r * 0.2, cy - r * 0.6, r * 0.85, r * 0.95, 1.5, col, sw * 0.9);
                self.stroke_rounded(pm, s, cx - r * 0.62, cy - r * 0.2, r * 0.85, r * 0.95, 1.5, col, sw * 0.9);
            }
            "link" => {
                self.stroke_rounded(pm, s, cx - r * 0.72, cy - r * 0.34, r * 0.82, r * 0.68, r * 0.34, col, sw);
                self.stroke_rounded(pm, s, cx - r * 0.1, cy - r * 0.34, r * 0.82, r * 0.68, r * 0.34, col, sw);
            }
            "send" => {
                self.draw_line(pm, s, cx, cy + r * 0.55, cx, cy - r * 0.55, col, sw);
                self.draw_line(pm, s, cx - r * 0.45, cy - r * 0.1, cx, cy - r * 0.58, col, sw);
                self.draw_line(pm, s, cx + r * 0.45, cy - r * 0.1, cx, cy - r * 0.58, col, sw);
            }
            "save" => {
                self.draw_line(pm, s, cx, cy - r * 0.58, cx, cy + r * 0.32, col, sw);
                self.draw_line(pm, s, cx - r * 0.4, cy - r * 0.05, cx, cy + r * 0.36, col, sw);
                self.draw_line(pm, s, cx + r * 0.4, cy - r * 0.05, cx, cy + r * 0.36, col, sw);
                self.draw_line(pm, s, cx - r * 0.6, cy + r * 0.64, cx + r * 0.6, cy + r * 0.64, col, sw);
            }
            "trash" => {
                self.draw_line(pm, s, cx - r * 0.62, cy - r * 0.45, cx + r * 0.62, cy - r * 0.45, col, sw);
                self.stroke_rounded(pm, s, cx - r * 0.46, cy - r * 0.45, r * 0.92, r * 1.12, 1.5, col, sw);
                self.draw_line(pm, s, cx - r * 0.24, cy - r * 0.68, cx + r * 0.24, cy - r * 0.68, col, sw);
            }
            "vol_low" => {
                let mut pb = PathBuilder::new();
                pb.move_to((cx - r * 0.68) * s, (cy - r * 0.24) * s);
                pb.line_to((cx - r * 0.28) * s, (cy - r * 0.24) * s);
                pb.line_to((cx + r * 0.12) * s, (cy - r * 0.58) * s);
                pb.line_to((cx + r * 0.12) * s, (cy + r * 0.58) * s);
                pb.line_to((cx - r * 0.28) * s, (cy + r * 0.24) * s);
                pb.line_to((cx - r * 0.68) * s, (cy + r * 0.24) * s);
                pb.close();
                if let Some(p) = pb.finish() {
                    fill_path(pm, &p, col);
                }
                self.draw_arc(pm, s, cx + r * 0.18, cy, r * 0.36, -42.0, 84.0, col, sw * 0.95);
            }
            "vol_high" => {
                let mut pb = PathBuilder::new();
                pb.move_to((cx - r * 0.78) * s, (cy - r * 0.24) * s);
                pb.line_to((cx - r * 0.4) * s, (cy - r * 0.24) * s);
                pb.line_to((cx - r * 0.02) * s, (cy - r * 0.58) * s);
                pb.line_to((cx - r * 0.02) * s, (cy + r * 0.58) * s);
                pb.line_to((cx - r * 0.4) * s, (cy + r * 0.24) * s);
                pb.line_to((cx - r * 0.78) * s, (cy + r * 0.24) * s);
                pb.close();
                if let Some(p) = pb.finish() {
                    fill_path(pm, &p, col);
                }
                self.draw_arc(pm, s, cx + r * 0.04, cy, r * 0.36, -42.0, 84.0, col, sw * 0.92);
                self.draw_arc(pm, s, cx + r * 0.04, cy, r * 0.68, -46.0, 92.0, col, sw * 0.92);
            }
            "vol_mute" => {
                let mut pb = PathBuilder::new();
                pb.move_to((cx - r * 0.74) * s, (cy - r * 0.24) * s);
                pb.line_to((cx - r * 0.34) * s, (cy - r * 0.24) * s);
                pb.line_to((cx + r * 0.06) * s, (cy - r * 0.58) * s);
                pb.line_to((cx + r * 0.06) * s, (cy + r * 0.58) * s);
                pb.line_to((cx - r * 0.34) * s, (cy + r * 0.24) * s);
                pb.line_to((cx - r * 0.74) * s, (cy + r * 0.24) * s);
                pb.close();
                if let Some(p) = pb.finish() {
                    fill_path(pm, &p, col);
                }
                self.draw_line(pm, s, cx + r * 0.3, cy - r * 0.24, cx + r * 0.76, cy + r * 0.24, col, sw);
                self.draw_line(pm, s, cx + r * 0.76, cy - r * 0.24, cx + r * 0.3, cy + r * 0.24, col, sw);
            }
            "sun" => {
                self.fill_circle(pm, s, cx, cy, r * 0.42, col);
                for i in 0..8 {
                    let a = (i as f32 * 45.0).to_radians();
                    self.draw_line(
                        pm, s,
                        cx + r * 0.62 * a.cos(), cy + r * 0.62 * a.sin(),
                        cx + r * 0.90 * a.cos(), cy + r * 0.90 * a.sin(),
                        col, sw * 0.95,
                    );
                }
            }
            "bolt" => {
                let mut pb = PathBuilder::new();
                pb.move_to((cx + r * 0.16) * s, (cy - r * 0.85) * s);
                pb.line_to((cx - r * 0.48) * s, (cy + r * 0.08) * s);
                pb.line_to((cx + r * 0.04) * s, (cy + r * 0.08) * s);
                pb.line_to((cx - r * 0.16) * s, (cy + r * 0.85) * s);
                pb.line_to((cx + r * 0.48) * s, (cy - r * 0.08) * s);
                pb.line_to((cx - r * 0.04) * s, (cy - r * 0.08) * s);
                pb.close();
                if let Some(p) = pb.finish() {
                    fill_path(pm, &p, col);
                }
            }
            "power" => {
                self.draw_arc(pm, s, cx, cy + r * 0.08, r * 0.66, -50.0, 280.0, col, sw);
                self.draw_line(pm, s, cx, cy - r * 0.78, cx, cy - r * 0.06, col, sw);
            }
            "lock" => {
                self.stroke_rounded(pm, s, cx - r * 0.56, cy - r * 0.08, r * 1.12, r * 0.88, 2.0, col, sw);
                self.draw_arc(pm, s, cx, cy - r * 0.10, r * 0.36, 180.0, 180.0, col, sw);
            }
            "moon" => {
                self.draw_arc(pm, s, cx + r * 0.05, cy, r * 0.68, 42.0, 245.0, col, sw * 1.1);
                self.draw_arc(pm, s, cx + r * 0.34, cy - r * 0.20, r * 0.52, 85.0, 165.0, col, sw * 0.9);
            }
            "spark" => {
                self.draw_line(pm, s, cx, cy - r * 0.82, cx, cy + r * 0.82, col, sw);
                self.draw_line(pm, s, cx - r * 0.82, cy, cx + r * 0.82, cy, col, sw);
                self.draw_line(pm, s, cx - r * 0.45, cy - r * 0.45, cx + r * 0.45, cy + r * 0.45, col, sw * 0.75);
                self.draw_line(pm, s, cx + r * 0.45, cy - r * 0.45, cx - r * 0.45, cy + r * 0.45, col, sw * 0.75);
            }
            "headphones" => {
                self.draw_arc(pm, s, cx, cy + r * 0.08, r * 0.68, 180.0, 180.0, col, sw * 1.05);
                self.fill_rounded(pm, s, cx - r * 0.84, cy + r * 0.04, r * 0.34, r * 0.68, r * 0.16, col);
                self.fill_rounded(pm, s, cx + r * 0.50, cy + r * 0.04, r * 0.34, r * 0.68, r * 0.16, col);
            }
            "mic" => {
                self.stroke_rounded(pm, s, cx - r * 0.30, cy - r * 0.76, r * 0.60, r * 0.94, r * 0.30, col, sw);
                self.draw_arc(pm, s, cx, cy - r * 0.05, r * 0.56, 0.0, 180.0, col, sw);
                self.draw_line(pm, s, cx, cy + r * 0.52, cx, cy + r * 0.82, col, sw);
                self.draw_line(pm, s, cx - r * 0.32, cy + r * 0.82, cx + r * 0.32, cy + r * 0.82, col, sw);
            }
            "stop" => {
                self.fill_rounded(pm, s, cx - r * 0.48, cy - r * 0.48, r * 0.96, r * 0.96, r * 0.18, col);
            }
            "bell" => {
                let mut pb = PathBuilder::new();
                pb.move_to((cx - r * 0.56) * s, (cy + r * 0.34) * s);
                pb.line_to((cx - r * 0.46) * s, (cy - r * 0.16) * s);
                pb.cubic_to(
                    (cx - r * 0.42) * s,
                    (cy - r * 0.66) * s,
                    (cx + r * 0.42) * s,
                    (cy - r * 0.66) * s,
                    (cx + r * 0.46) * s,
                    (cy - r * 0.16) * s,
                );
                pb.line_to((cx + r * 0.56) * s, (cy + r * 0.34) * s);
                if let Some(p) = pb.finish() {
                    stroke_path(pm, &p, col, sw * s);
                }
                self.draw_line(pm, s, cx - r * 0.72, cy + r * 0.36, cx + r * 0.72, cy + r * 0.36, col, sw);
                self.fill_circle(pm, s, cx, cy + r * 0.66, (r * 0.19).max(1.2), col);
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_rounded(&self, pm: &mut Pixmap, s: f32, x: f32, y: f32, w: f32, h: f32, r: f32, col: (u8, u8, u8, u8)) {
        if let Some(path) = rounded_rect_path(x * s, y * s, w * s, h * s, r * s, r * s) {
            fill_path(pm, &path, col);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stroke_rounded(&self, pm: &mut Pixmap, s: f32, x: f32, y: f32, w: f32, h: f32, r: f32, col: (u8, u8, u8, u8), width: f32) {
        if let Some(path) = rounded_rect_path(x * s, y * s, w * s, h * s, r * s, r * s) {
            stroke_path(pm, &path, col, width * s);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_rect(&self, pm: &mut Pixmap, s: f32, x: f32, y: f32, w: f32, h: f32, col: (u8, u8, u8, u8)) {
        if let Some(rect) = Rect::from_xywh(x * s, y * s, (w * s).max(1.0), (h * s).max(1.0)) {
            let mut paint = Paint::default();
            paint.set_color_rgba8(col.0, col.1, col.2, col.3);
            paint.anti_alias = true;
            pm.fill_rect(rect, &paint, Transform::identity(), None);
        }
    }

    fn fill_circle(&self, pm: &mut Pixmap, s: f32, cx: f32, cy: f32, r: f32, col: (u8, u8, u8, u8)) {
        if let Some(p) = PathBuilder::from_circle(cx * s, cy * s, r * s) {
            fill_path(pm, &p, col);
        }
    }

    fn stroke_circle(&self, pm: &mut Pixmap, s: f32, cx: f32, cy: f32, r: f32, col: (u8, u8, u8, u8), width: f32) {
        if let Some(p) = PathBuilder::from_circle(cx * s, cy * s, r * s) {
            stroke_path(pm, &p, col, width * s);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_line(&self, pm: &mut Pixmap, s: f32, x1: f32, y1: f32, x2: f32, y2: f32, col: (u8, u8, u8, u8), width: f32) {
        let mut pb = PathBuilder::new();
        pb.move_to(x1 * s, y1 * s);
        pb.line_to(x2 * s, y2 * s);
        if let Some(p) = pb.finish() {
            stroke_path(pm, &p, col, width * s);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_arc(&self, pm: &mut Pixmap, s: f32, cx: f32, cy: f32, r: f32, start_deg: f32, sweep_deg: f32, col: (u8, u8, u8, u8), width: f32) {
        let steps = ((sweep_deg.abs() / 6.0).ceil() as usize).max(4);
        let mut pb = PathBuilder::new();
        for i in 0..=steps {
            let deg = start_deg + sweep_deg * (i as f32 / steps as f32);
            let rad = deg.to_radians();
            let px = (cx + r * rad.cos()) * s;
            let py = (cy + r * rad.sin()) * s;
            if i == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        if let Some(p) = pb.finish() {
            stroke_path(pm, &p, col, width * s);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn blit_rgba(
        &self,
        pm: &mut Pixmap,
        s: f32,
        src: &[u8],
        sw: u32,
        sh: u32,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        opacity: f32,
        corner_r: f32,
    ) {
        if sw == 0 || sh == 0 || src.len() < (sw * sh * 4) as usize {
            return;
        }
        let pm_w = pm.width() as i32;
        let pm_h = pm.height() as i32;
        let dst = pm.data_mut();

        if sw == 0 || sh == 0 || src.len() < (sw as usize * sh as usize * 4) {
            return;
        }
        let x0 = (dx * s).floor() as i32;
        let y0 = (dy * s).floor() as i32;
        let w_px = (dw * s).round().max(1.0) as i32;
        let h_px = (dh * s).round().max(1.0) as i32;
        let r_px = corner_r * s;

        for py in 0..h_px {
            let ty = y0 + py;
            if ty < 0 || ty >= pm_h {
                continue;
            }
            let v = (py as f32 + 0.5) / (h_px as f32) * (sh as f32) - 0.5;
            let sy0 = (v.floor() as i32).clamp(0, sh as i32 - 1) as u32;
            let sy1 = (sy0 + 1).min(sh - 1);
            let fy = (v - sy0 as f32).clamp(0.0, 1.0);

            for px in 0..w_px {
                let tx = x0 + px;
                if tx < 0 || tx >= pm_w {
                    continue;
                }
                let mut mask = opacity;
                if r_px > 0.5 {
                    let fx_local = px as f32 + 0.5;
                    let fy_local = py as f32 + 0.5;
                    let rx = (w_px as f32 * 0.5 - (fx_local - w_px as f32 * 0.5).abs()).min(r_px);
                    let ry = (h_px as f32 * 0.5 - (fy_local - h_px as f32 * 0.5).abs()).min(r_px);
                    if rx < r_px && ry < r_px {
                        let dist = ((r_px - rx).powi(2) + (r_px - ry).powi(2)).sqrt();
                        let cov = (r_px - dist + 0.5).clamp(0.0, 1.0);
                        mask *= cov;
                        if mask <= 0.004 {
                            continue;
                        }
                    }
                }

                let u = (px as f32 + 0.5) / (w_px as f32) * (sw as f32) - 0.5;
                let sx0 = (u.floor() as i32).clamp(0, sw as i32 - 1) as u32;
                let sx1 = (sx0 + 1).min(sw - 1);
                let fx = (u - sx0 as f32).clamp(0.0, 1.0);

                let idx00 = ((sy0 * sw + sx0) * 4) as usize;
                let idx10 = ((sy0 * sw + sx1) * 4) as usize;
                let idx01 = ((sy1 * sw + sx0) * 4) as usize;
                let idx11 = ((sy1 * sw + sx1) * 4) as usize;

                let sample = |ch: usize| -> f32 {
                    let top = src[idx00 + ch] as f32 * (1.0 - fx) + src[idx10 + ch] as f32 * fx;
                    let bot = src[idx01 + ch] as f32 * (1.0 - fx) + src[idx11 + ch] as f32 * fx;
                    top * (1.0 - fy) + bot * fy
                };
                let sa = (sample(3) / 255.0) * mask;
                if sa <= 0.004 {
                    continue;
                }
                let sr = sample(0) * sa;
                let sg = sample(1) * sa;
                let sb = sample(2) * sa;

                let di = ((ty * pm_w + tx) * 4) as usize;
                let inv = 1.0 - sa;
                dst[di] = (sr + dst[di] as f32 * inv).clamp(0.0, 255.0) as u8;
                dst[di + 1] = (sg + dst[di + 1] as f32 * inv).clamp(0.0, 255.0) as u8;
                dst[di + 2] = (sb + dst[di + 2] as f32 * inv).clamp(0.0, 255.0) as u8;
                dst[di + 3] = (sa * 255.0 + dst[di + 3] as f32 * inv).clamp(0.0, 255.0) as u8;
            }
        }
    }

    fn font_ref(&self, weight: FontWeight) -> &fontdue::Font {
        match weight {
            FontWeight::Regular => &self.font_reg,
            FontWeight::Medium => &self.font_med,
            FontWeight::LyricSoft => &self.font_semi,
            FontWeight::Bold => &self.font_bold,
        }
    }

    fn get_glyph(&mut self, ch: char, px_size: f32, weight: FontWeight) -> &CachedGlyph {
        let key = GlyphKey {
            weight,
            px_x4: (px_size * 4.0).round() as u16,
            ch,
        };
        if !self.glyphs.contains_key(&key) {
            let font = self.font_ref(weight);
            let has_local = ch.is_whitespace() || ch.is_control() || font.lookup_glyph_index(ch) != 0;
            let glyph = if has_local {
                let (metrics, bitmap) = font.rasterize(ch, px_size);
                CachedGlyph { metrics, bitmap }
            } else {
                let win_w = match weight {
                    FontWeight::Regular => 400,
                    FontWeight::Medium => 500,
                    FontWeight::LyricSoft => 600,
                    FontWeight::Bold => 700,
                };
                if let Some(sg) = crate::win_system::rasterize_system_glyph(ch, px_size, win_w) {
                    CachedGlyph {
                        metrics: fontdue::Metrics {
                            xmin: sg.xmin,
                            ymin: sg.ymin,
                            width: sg.width,
                            height: sg.height,
                            advance_width: sg.advance_width,
                            advance_height: 0.0,
                            bounds: fontdue::OutlineBounds {
                                xmin: sg.xmin as f32,
                                ymin: sg.ymin as f32,
                                width: sg.width as f32,
                                height: sg.height as f32,
                            },
                        },
                        bitmap: sg.bitmap,
                    }
                } else {
                    let (metrics, bitmap) = font.rasterize(ch, px_size);
                    CachedGlyph { metrics, bitmap }
                }
            };
            self.glyphs.insert(key, glyph);
        }
        self.glyphs.get(&key).unwrap()
    }

    fn measure_text_w(&mut self, text: &str, px_size: f32, weight: FontWeight, tracking_em: f32) -> f32 {
        let track = px_size * tracking_em;
        let mut w = 0.0f32;
        let mut prev: Option<char> = None;
        for ch in text.chars() {
            if let Some(p) = prev {
                w += self.font_ref(weight).horizontal_kern(p, ch, px_size).unwrap_or(0.0) + track;
            }
            w += self.get_glyph(ch, px_size, weight).metrics.advance_width;
            prev = Some(ch);
        }
        w
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_tracked(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        text: &str,
        x: f32,
        cy: f32,
        max_w: f32,
        size: f32,
        weight: FontWeight,
        tracking_em: f32,
        col: (u8, u8, u8, u8),
        align: Align,
    ) {
        if text.is_empty() || max_w <= 2.0 {
            return;
        }
        let px_size = size * s;
        let max_px = max_w * s;
        let track = px_size * tracking_em;

        let mut render_str = String::new();
        let full_w = self.measure_text_w(text, px_size, weight, tracking_em);
        let draw_w = if full_w <= max_px {
            render_str.push_str(text);
            full_w
        } else {
            let ell_w = self.measure_text_w("…", px_size, weight, tracking_em);
            let mut acc = 0.0f32;
            let mut prev: Option<char> = None;
            for ch in text.chars() {
                let kern = prev
                    .map(|p| self.font_ref(weight).horizontal_kern(p, ch, px_size).unwrap_or(0.0) + track)
                    .unwrap_or(0.0);
                let adv = self.get_glyph(ch, px_size, weight).metrics.advance_width;
                if acc + kern + adv + ell_w > max_px {
                    break;
                }
                render_str.push(ch);
                acc += kern + adv;
                prev = Some(ch);
            }
            render_str.push('…');
            acc + ell_w
        };

        let mut pen_x = match align {
            Align::Left => (x * s).round(),
            Align::Center => (x * s + (max_px - draw_w) * 0.5).round(),
            Align::Right => (x * s + (max_px - draw_w)).round(),
        };
        let baseline = (cy * s + px_size * 0.34).round();

        let pm_w = pm.width() as i32;
        let pm_h = pm.height() as i32;
        let col_a = col.3 as f32 / 255.0;

        let mut prev: Option<char> = None;
        for ch in render_str.chars() {
            if let Some(p) = prev {
                pen_x += self.font_ref(weight).horizontal_kern(p, ch, px_size).unwrap_or(0.0) + track;
            }
            let g = self.get_glyph(ch, px_size, weight);
            let metrics = g.metrics;
            let gw = metrics.width as i32;
            let gh = metrics.height as i32;
            let gx0 = (pen_x + metrics.xmin as f32).round() as i32;
            let gy0 = (baseline - (metrics.ymin + gh) as f32).round() as i32;

            if gw > 0 && gh > 0 {
                let bmp = &g.bitmap;
                let dst = pm.data_mut();
                for by in 0..gh {
                    let ty = gy0 + by;
                    if ty < 0 || ty >= pm_h {
                        continue;
                    }
                    let row_off = (by * gw) as usize;
                    for bx in 0..gw {
                        let tx = gx0 + bx;
                        if tx < 0 || tx >= pm_w {
                            continue;
                        }
                        let cov = bmp[row_off + bx as usize];
                        if cov == 0 {
                            continue;
                        }
                        let t = cov as f32 / 255.0;
                        let cov_f = ((t - 0.08) / 0.78).clamp(0.0, 1.0).powf(0.88);
                        if cov_f <= 0.002 {
                            continue;
                        }
                        let sa = cov_f * col_a;
                        let inv = 1.0 - sa;
                        let di = ((ty * pm_w + tx) * 4) as usize;
                        dst[di] = (col.0 as f32 * sa + dst[di] as f32 * inv).clamp(0.0, 255.0) as u8;
                        dst[di + 1] = (col.1 as f32 * sa + dst[di + 1] as f32 * inv).clamp(0.0, 255.0) as u8;
                        dst[di + 2] = (col.2 as f32 * sa + dst[di + 2] as f32 * inv).clamp(0.0, 255.0) as u8;
                        dst[di + 3] = (sa * 255.0 + dst[di + 3] as f32 * inv).clamp(0.0, 255.0) as u8;
                    }
                }
            }
            pen_x += metrics.advance_width;
            prev = Some(ch);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_lyric_line_masked(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        text: &str,
        x: f32,
        cy: f32,
        max_w: f32,
        size: f32,
        weight: FontWeight,
        tracking_em: f32,
        col: (u8, u8, u8, u8),
        align: Align,
        clip_y0: f32,
        clip_y1: f32,
        fade_y: f32,
    ) {
        if text.is_empty() || max_w <= 2.0 || col.3 == 0 {
            return;
        }
        let px_size = size * s;
        let max_px = max_w * s;
        let track = px_size * tracking_em;
        let view_x0 = x * s;
        let view_x1 = view_x0 + max_px;
        let vy0 = clip_y0 * s;
        let vy1 = clip_y1 * s;
        let fy_pad = (fade_y * s).max(1.0);

        let full_w = self.measure_text_w(text, px_size, weight, tracking_em);
        let overflow = full_w > max_px;
        let mut pen_x = if overflow {
            view_x0
        } else {
            match align {
                Align::Left => view_x0,
                Align::Center => view_x0 + (max_px - full_w) * 0.5,
                Align::Right => view_x1 - full_w,
            }
        };
        let fade_right = if overflow { (18.0 * s).min(max_px * 0.25) } else { 0.0 };
        let baseline_f = cy * s + px_size * 0.34;
        let pm_w = pm.width() as i32;
        let pm_h = pm.height() as i32;
        let col_a = col.3 as f32 / 255.0;

        let mut prev: Option<char> = None;
        for ch in text.chars() {
            if let Some(p) = prev {
                pen_x += self.font_ref(weight).horizontal_kern(p, ch, px_size).unwrap_or(0.0) + track;
            }
            if pen_x > view_x1 + 2.0 * s {
                break;
            }
            let g = self.get_glyph(ch, px_size, weight);
            let metrics = g.metrics;
            let gw = metrics.width as i32;
            let gh = metrics.height as i32;
            let gx0 = (pen_x + metrics.xmin as f32).round() as i32;
            let gy_f = baseline_f - (metrics.ymin + gh) as f32;
            let gy_i = gy_f.floor() as i32;
            let frac_y = (gy_f - gy_i as f32).clamp(0.0, 1.0);
            let wy0 = 1.0 - frac_y;
            let wy1 = frac_y;

            if gw > 0 && gh > 0 && (gx0 as f32) < view_x1 && ((gx0 + gw) as f32) > view_x0 {
                let bmp = &g.bitmap;
                let dst = pm.data_mut();
                for by in 0..=gh {
                    let ty = gy_i + by;
                    if ty < 0 || ty >= pm_h {
                        continue;
                    }
                    let ty_f = ty as f32 + 0.5;
                    if ty_f <= vy0 || ty_f >= vy1 {
                        continue;
                    }
                    let vm_top = smoothstep(vy0, vy0 + fy_pad, ty_f);
                    let vm_bot = smoothstep(vy1, vy1 - fy_pad, ty_f);
                    let v_mask = vm_top * vm_bot;
                    if v_mask <= 0.004 {
                        continue;
                    }
                    let r_top = if by < gh { Some((by * gw) as usize) } else { None };
                    let r_bot = if by > 0 { Some(((by - 1) * gw) as usize) } else { None };
                    for bx in 0..gw {
                        let tx = gx0 + bx;
                        if tx < 0 || tx >= pm_w {
                            continue;
                        }
                        let tx_f = tx as f32 + 0.5;
                        if tx_f < view_x0 || tx_f > view_x1 {
                            continue;
                        }
                        let c0 = r_top.map(|o| bmp[o + bx as usize] as f32).unwrap_or(0.0);
                        let c1 = r_bot.map(|o| bmp[o + bx as usize] as f32).unwrap_or(0.0);
                        let cov_raw = (c0 * wy0 + c1 * wy1) / 255.0;
                        if cov_raw <= 0.02 {
                            continue;
                        }
                        let cov_f = ((cov_raw - 0.08) / 0.78).clamp(0.0, 1.0).powf(0.88);
                        if cov_f <= 0.002 {
                            continue;
                        }
                        let h_mask = if fade_right > 0.0 {
                            smoothstep(view_x1, view_x1 - fade_right, tx_f)
                        } else {
                            1.0
                        };
                        let sa = cov_f * col_a * v_mask * h_mask;
                        if sa <= 0.002 {
                            continue;
                        }
                        let inv = 1.0 - sa;
                        let di = ((ty * pm_w + tx) * 4) as usize;
                        dst[di] = (col.0 as f32 * sa + dst[di] as f32 * inv).clamp(0.0, 255.0) as u8;
                        dst[di + 1] = (col.1 as f32 * sa + dst[di + 1] as f32 * inv).clamp(0.0, 255.0) as u8;
                        dst[di + 2] = (col.2 as f32 * sa + dst[di + 2] as f32 * inv).clamp(0.0, 255.0) as u8;
                        dst[di + 3] = (sa * 255.0 + dst[di + 3] as f32 * inv).clamp(0.0, 255.0) as u8;
                    }
                }
            }
            pen_x += metrics.advance_width;
            prev = Some(ch);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_lyric_sing_line(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        text: &str,
        x: f32,
        cy: f32,
        max_w: f32,
        size: f32,
        weight: FontWeight,
        tracking_em: f32,
        sung_col: (u8, u8, u8, u8),
        unsung_col: (u8, u8, u8, u8),
        accent: (u8, u8, u8),
        progress: f32,
        lift_px: f32,
        align: Align,
        clip_y0: f32,
        clip_y1: f32,
        fade_y: f32,
    ) {
        if text.is_empty() || max_w <= 2.0 {
            return;
        }
        let px_size = size * s;
        let max_px = max_w * s;
        let track = px_size * tracking_em;
        let view_x0 = x * s;
        let view_x1 = view_x0 + max_px;
        let vy0 = clip_y0 * s;
        let vy1 = clip_y1 * s;
        let fy_pad = (fade_y * s).max(1.0);

        let mut chars_pos: Vec<(char, f32, usize)> = Vec::with_capacity(text.len());
        let mut word_spans: Vec<(f32, f32)> = Vec::with_capacity(12);
        let mut cursor = 0.0f32;
        let mut prev: Option<char> = None;
        let mut cur_word_start: Option<f32> = None;
        let mut cur_word_idx = 0usize;

        for ch in text.chars() {
            if let Some(p) = prev {
                cursor += self.font_ref(weight).horizontal_kern(p, ch, px_size).unwrap_or(0.0) + track;
            }
            let adv = self.get_glyph(ch, px_size, weight).metrics.advance_width;
            if ch.is_whitespace() {
                if let Some(ws) = cur_word_start.take() {
                    word_spans.push((ws, cursor.max(ws + 4.0 * s)));
                }
                chars_pos.push((ch, cursor, usize::MAX));
            } else if is_cjk_syllable(ch) {
                if let Some(ws) = cur_word_start.take() {
                    word_spans.push((ws, cursor.max(ws + 4.0 * s)));
                }
                let idx = word_spans.len();
                word_spans.push((cursor, cursor + adv.max(6.0 * s)));
                chars_pos.push((ch, cursor, idx));
            } else {
                if cur_word_start.is_none() {
                    cur_word_start = Some(cursor);
                    cur_word_idx = word_spans.len();
                }
                chars_pos.push((ch, cursor, cur_word_idx));
            }
            cursor += adv;
            prev = Some(ch);
        }
        if let Some(ws) = cur_word_start.take() {
            word_spans.push((ws, cursor.max(ws + 4.0 * s)));
        }
        let full_w = cursor;

        let prog = progress.clamp(0.0, 1.0);
        let (base_x, fade_left, fade_right) = if full_w <= max_px {
            let bx = match align {
                Align::Left => view_x0,
                Align::Center => view_x0 + (max_px - full_w) * 0.5,
                Align::Right => view_x1 - full_w,
            };
            (bx, 0.0f32, 0.0f32)
        } else {
            let overflow = full_w - max_px + 8.0 * s;
            let scroll_x = overflow * smoothstep(0.10, 0.90, prog);
            let fl = if scroll_x > 1.0 { (16.0 * s).min(max_px * 0.18) } else { 0.0 };
            let fr = if (overflow - scroll_x) > 1.0 { (16.0 * s).min(max_px * 0.18) } else { 0.0 };
            (view_x0 - scroll_x, fl, fr)
        };

        let feather = (34.0 * s).max(16.0);
        let sweep_local = (full_w + feather * 1.15) * prog - feather * 0.45;
        let sweep_x = base_x + sweep_local;
        let baseline_f = cy * s + px_size * 0.34;
        let pm_w = pm.width() as i32;
        let pm_h = pm.height() as i32;
        let sung_a = sung_col.3 as f32 / 255.0;
        let unsung_a = unsung_col.3 as f32 / 255.0;

        let glow_r = (255.0 * 0.80 + accent.0 as f32 * 0.20).min(255.0);
        let glow_g = (255.0 * 0.80 + accent.1 as f32 * 0.20).min(255.0);
        let glow_b = (255.0 * 0.80 + accent.2 as f32 * 0.20).min(255.0);

        let mut word_anim: Vec<(f32, f32)> = Vec::with_capacity(word_spans.len());
        for &(wx0, wx1) in &word_spans {
            let ww = (wx1 - wx0).max(10.0 * s);
            let wp = (sweep_local - wx0) / ww;
            let enter = smoothstep(-0.35, 0.45, wp);
            let settle = smoothstep(0.85, 1.75, wp);
            let lift = enter * (1.0 - 0.72 * settle);
            let dy = -lift * lift_px * s;
            let glow = enter * (1.0 - 0.65 * smoothstep(0.75, 1.65, wp));
            word_anim.push((dy, glow));
        }

        let glow_rad = (2.3 * s).round().max(1.0) as i32;
        for &(ch, rel_x, widx) in &chars_pos {
            if widx == usize::MAX {
                continue;
            }
            let (w_dy, w_glow) = word_anim[widx];
            if w_glow <= 0.10 {
                continue;
            }
            let g = self.get_glyph(ch, px_size, weight);
            let metrics = g.metrics;
            let gw = metrics.width as i32;
            let gh = metrics.height as i32;
            if gw <= 0 || gh <= 0 {
                continue;
            }
            let gx0 = (base_x + rel_x + metrics.xmin as f32).round() as i32;
            if (gx0 + gw + glow_rad) as f32 <= view_x0 || (gx0 - glow_rad) as f32 >= view_x1 {
                continue;
            }
            let gy0 = (baseline_f + w_dy - (metrics.ymin + gh) as f32).round() as i32;
            let bmp = &g.bitmap;
            let dst = pm.data_mut();
            let base_ga = 0.095 * w_glow * sung_a;
            let step = (s.round() as usize).max(1);
            for by in (0..gh).step_by(step) {
                let row_off = (by * gw) as usize;
                for bx in (0..gw).step_by(step) {
                    let cov = bmp[row_off + bx as usize];
                    if cov < 115 {
                        continue;
                    }
                    let cx_p = gx0 + bx;
                    let cy_p = gy0 + by;
                    let mix = smoothstep(-0.5, 0.5, (sweep_x - cx_p as f32) / feather);
                    if mix <= 0.08 {
                        continue;
                    }
                    let ga = base_ga * (cov as f32 / 255.0) * mix;
                    for &(ox, oy, wt) in &[
                        (-glow_rad, 0, 0.72f32),
                        (glow_rad, 0, 0.72),
                        (0, -glow_rad, 0.72),
                        (0, glow_rad, 0.72),
                        (0, 0, 1.0),
                    ] {
                        let tx = cx_p + ox;
                        let ty = cy_p + oy;
                        if tx < 0 || tx >= pm_w || ty < 0 || ty >= pm_h {
                            continue;
                        }
                        let tx_f = tx as f32 + 0.5;
                        let ty_f = ty as f32 + 0.5;
                        if tx_f < view_x0 || tx_f > view_x1 || ty_f <= vy0 || ty_f >= vy1 {
                            continue;
                        }
                        let v_mask = smoothstep(vy0, vy0 + fy_pad, ty_f) * smoothstep(vy1, vy1 - fy_pad, ty_f);
                        let h_l = if fade_left > 0.0 { smoothstep(view_x0, view_x0 + fade_left, tx_f) } else { 1.0 };
                        let h_r = if fade_right > 0.0 { smoothstep(view_x1, view_x1 - fade_right, tx_f) } else { 1.0 };
                        let sa = ga * wt * v_mask * h_l * h_r;
                        if sa <= 0.002 {
                            continue;
                        }
                        let inv = 1.0 - sa;
                        let di = ((ty * pm_w + tx) * 4) as usize;
                        dst[di] = (glow_r * sa + dst[di] as f32 * inv).min(255.0) as u8;
                        dst[di + 1] = (glow_g * sa + dst[di + 1] as f32 * inv).min(255.0) as u8;
                        dst[di + 2] = (glow_b * sa + dst[di + 2] as f32 * inv).min(255.0) as u8;
                        dst[di + 3] = (sa * 255.0 + dst[di + 3] as f32 * inv).min(255.0) as u8;
                    }
                }
            }
        }

        for &(ch, rel_x, widx) in &chars_pos {
            if widx == usize::MAX {
                continue;
            }
            let (w_dy, _) = word_anim[widx];
            let g = self.get_glyph(ch, px_size, weight);
            let metrics = g.metrics;
            let gw = metrics.width as i32;
            let gh = metrics.height as i32;
            if gw <= 0 || gh <= 0 {
                continue;
            }
            let gx_f = base_x + rel_x + metrics.xmin as f32;
            let gx_i = gx_f.floor() as i32;
            if (gx_i + gw + 1) as f32 <= view_x0 || (gx_i as f32) >= view_x1 {
                continue;
            }
            let frac_x = (gx_f - gx_i as f32).clamp(0.0, 1.0);
            let wx0 = 1.0 - frac_x;
            let wx1 = frac_x;
            let gy_f = baseline_f + w_dy - (metrics.ymin + gh) as f32;
            let gy_i = gy_f.floor() as i32;
            let frac_y = (gy_f - gy_i as f32).clamp(0.0, 1.0);
            let wy0 = 1.0 - frac_y;
            let wy1 = frac_y;

            let bmp = &g.bitmap;
            let dst = pm.data_mut();
            for by in 0..=gh {
                let ty = gy_i + by;
                if ty < 0 || ty >= pm_h {
                    continue;
                }
                let ty_f = ty as f32 + 0.5;
                if ty_f <= vy0 || ty_f >= vy1 {
                    continue;
                }
                let v_mask = smoothstep(vy0, vy0 + fy_pad, ty_f) * smoothstep(vy1, vy1 - fy_pad, ty_f);
                if v_mask <= 0.004 {
                    continue;
                }
                let r_top = if by < gh { Some((by * gw) as usize) } else { None };
                let r_bot = if by > 0 { Some(((by - 1) * gw) as usize) } else { None };
                for bx in 0..=gw {
                    let tx = gx_i + bx;
                    if tx < 0 || tx >= pm_w {
                        continue;
                    }
                    let tx_f = tx as f32 + 0.5;
                    if tx_f < view_x0 || tx_f > view_x1 {
                        continue;
                    }
                    let t00 = if bx < gw { r_top.map(|o| bmp[o + bx as usize] as f32).unwrap_or(0.0) } else { 0.0 };
                    let t10 = if bx > 0 { r_top.map(|o| bmp[o + (bx - 1) as usize] as f32).unwrap_or(0.0) } else { 0.0 };
                    let t01 = if bx < gw { r_bot.map(|o| bmp[o + bx as usize] as f32).unwrap_or(0.0) } else { 0.0 };
                    let t11 = if bx > 0 { r_bot.map(|o| bmp[o + (bx - 1) as usize] as f32).unwrap_or(0.0) } else { 0.0 };
                    let row0 = t00 * wx0 + t10 * wx1;
                    let row1 = t01 * wx0 + t11 * wx1;
                    let cov_raw = (row0 * wy0 + row1 * wy1) / 255.0;
                    if cov_raw <= 0.02 {
                        continue;
                    }
                    let cov_f = ((cov_raw - 0.08) / 0.78).clamp(0.0, 1.0).powf(0.88);
                    if cov_f <= 0.002 {
                        continue;
                    }
                    let h_l = if fade_left > 0.0 { smoothstep(view_x0, view_x0 + fade_left, tx_f) } else { 1.0 };
                    let h_r = if fade_right > 0.0 { smoothstep(view_x1, view_x1 - fade_right, tx_f) } else { 1.0 };
                    let mix = smoothstep(-0.5, 0.5, (sweep_x - tx_f) / feather);
                    let col_a = unsung_a + (sung_a - unsung_a) * mix;
                    let sa = cov_f * col_a * v_mask * h_l * h_r;
                    if sa <= 0.002 {
                        continue;
                    }
                    let inv = 1.0 - sa;
                    let di = ((ty * pm_w + tx) * 4) as usize;
                    dst[di] = (sung_col.0 as f32 * sa + dst[di] as f32 * inv).clamp(0.0, 255.0) as u8;
                    dst[di + 1] = (sung_col.1 as f32 * sa + dst[di + 1] as f32 * inv).clamp(0.0, 255.0) as u8;
                    dst[di + 2] = (sung_col.2 as f32 * sa + dst[di + 2] as f32 * inv).clamp(0.0, 255.0) as u8;
                    dst[di + 3] = (sa * 255.0 + dst[di + 3] as f32 * inv).clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_lyric_breathing_dots(
        &mut self,
        pm: &mut Pixmap,
        s: f32,
        anchor_x: f32,
        cy: f32,
        base_r: f32,
        spacing: f32,
        wait_prog: f32,
        rem_sec: f32,
        phase: f32,
        accent: (u8, u8, u8),
        align: Align,
    ) {
        let exit_scale = smoothstep(0.0, 0.40, rem_sec);
        if exit_scale <= 0.02 {
            return;
        }
        let start_x = match align {
            Align::Center => anchor_x - spacing,
            Align::Left => anchor_x,
            Align::Right => anchor_x - spacing * 2.0,
        };
        for k in 0..3 {
            let kf = k as f32;
            let wave = 0.5 + 0.5 * (phase * 0.9 - kf * 0.95).sin();
            let fill = smoothstep(kf * 0.28, (kf + 1.0) * 0.32, wait_prog);
            let r = base_r * (0.76 + 0.28 * wave + 0.14 * fill) * exit_scale;
            let alpha = ((78.0 + 92.0 * wave + 85.0 * fill) * exit_scale).clamp(0.0, 255.0) as u8;
            let cx = start_x + kf * spacing;
            let dy = -1.2 * wave * exit_scale;
            if fill > 0.2 {
                let ha = ((28.0 * fill * exit_scale) as u8).max(1);
                let hr = (255.0 * 0.78 + accent.0 as f32 * 0.22) as u8;
                let hg = (255.0 * 0.78 + accent.1 as f32 * 0.22) as u8;
                let hb = (255.0 * 0.78 + accent.2 as f32 * 0.22) as u8;
                self.fill_circle(pm, s, cx, cy + dy, r * 1.9, (hr, hg, hb, ha));
            }
            self.fill_circle(pm, s, cx, cy + dy, r, (255, 255, 255, alpha));
        }
    }
}

const IDLE_AMBIENT_RGB: (f32, f32, f32) = (68.0, 124.0, 228.0);
const IDLE_RAW_RGB: (f32, f32, f32) = (178.0, 194.0, 255.0);

#[inline(always)]
fn step_color_linear(cur: (f32, f32, f32), target: (f32, f32, f32), k: f32) -> (f32, f32, f32) {
    let blend = |a: f32, b: f32| -> f32 {
        let a2 = (a / 255.0).clamp(0.0, 1.0).powi(2);
        let b2 = (b / 255.0).clamp(0.0, 1.0).powi(2);
        (a2 + (b2 - a2) * k).clamp(0.0, 1.0).sqrt() * 255.0
    };
    (
        blend(cur.0, target.0),
        blend(cur.1, target.1),
        blend(cur.2, target.2),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ThemeKind {
    Obsidian,
    Ambient,
    Midnight,
    Aurora,
}

struct IslandTheme {
    kind: ThemeKind,
    base_r: u8,
    base_g: u8,
    base_b: u8,
    phase: f32,
    lit: bool,
    accent: (f32, f32, f32),
    ambient_mix: f32,
}

#[inline(always)]
fn lerp3(a: (f32, f32, f32), b: (f32, f32, f32), t: f32) -> (f32, f32, f32) {
    let t = t.clamp(0.0, 1.0);
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

/// Refines extracted album RGB so Ambient aura stays clean and never turns muddy gray.
fn boost_vibrant(rgb: (u8, u8, u8)) -> (f32, f32, f32) {
    let (r, g, b) = (rgb.0 as f32 / 255.0, rgb.1 as f32 / 255.0, rgb.2 as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let mid = (r + g + b) * (1.0 / 3.0);
    if max - min < 0.04 {
        return (186.0, 204.0, 228.0); // Calm lunar-silver fallback for monochrome covers
    }
    let scale = (0.88 / max.max(0.28)).min(1.9);
    let sat = 1.38;
    (
        ((mid + (r - mid) * sat) * scale * 255.0).clamp(0.0, 255.0),
        ((mid + (g - mid) * sat) * scale * 255.0).clamp(0.0, 255.0),
        ((mid + (b - mid) * sat) * scale * 255.0).clamp(0.0, 255.0),
    )
}

impl IslandTheme {
    fn from_name(
        raw: &str,
        ambient_accent: (f32, f32, f32),
        ambient_mix: f32,
        phase: f32,
        lit: bool,
    ) -> Self {
        let kind = match crate::state::normalize_glass_theme(raw) {
            "ambient" => ThemeKind::Ambient,
            "midnight" => ThemeKind::Midnight,
            "aurora" => ThemeKind::Aurora,
            _ => ThemeKind::Obsidian,
        };
        let (base_r, base_g, base_b) = match kind {
            ThemeKind::Obsidian => (0, 0, 0),
            ThemeKind::Ambient => (4, 5, 8),
            ThemeKind::Midnight => (4, 6, 12),
            ThemeKind::Aurora => (4, 7, 10),
        };
        Self {
            kind,
            base_r,
            base_g,
            base_b,
            phase,
            lit,
            accent: ambient_accent,
            ambient_mix: ambient_mix.clamp(0.0, 1.0),
        }
    }

    #[inline(always)]
    fn sample_fill(&self, x: f32, y: f32, edge_t: f32) -> (u8, u8, u8) {
        let p = self.phase * 0.45;
        let breath = 0.88 + 0.16 * (p * 0.85).sin();
        match self.kind {
            ThemeKind::Obsidian => (0, 0, 0),
            ThemeKind::Ambient => {
                // Smoothly morphs between calm deep space-blue (idle) and lush album aura (playing)
                // with zero hard cut when tracks start, stop, or change album art.
                let m = self.ambient_mix;
                let cx = (0.28 + 0.16 * (p * 0.55).sin()) * (1.0 - m)
                    + (0.18 + 0.05 * p.cos()) * m;
                let cy = (0.42 + 0.10 * (p * 0.42).cos()) * (1.0 - m)
                    + (0.42 + 0.08 * p.sin()) * m;
                let sx = 1.15 + 0.09 * m;
                let sy = 1.15 - 0.01 * m;
                let dx = (x - cx) * sx;
                let dy = (y - cy) * sy;
                let aura_amp = 0.34 + 0.10 * m;
                let aura = (1.0 - (dx * dx + dy * dy)).max(0.0).powi(2) * aura_amp * breath;
                let soft_wash = (1.0 - x * 0.78).clamp(0.14, 1.0) * edge_t * edge_t * (0.10 * m) * breath;
                let w = aura + soft_wash;
                (
                    (self.base_r as f32 + self.accent.0 * w).min(255.0) as u8,
                    (self.base_g as f32 + self.accent.1 * w).min(255.0) as u8,
                    (self.base_b as f32 + self.accent.2 * w).min(255.0) as u8,
                )
            }
            ThemeKind::Midnight => {
                // Soft deep space-blue & twilight-indigo interior aura (zero neon border)
                let dx1 = (x - (0.22 + 0.14 * (p * 0.50).sin())) * 1.18;
                let dy1 = (y - (0.38 + 0.10 * (p * 0.40).cos())) * 1.15;
                let dx2 = (x - (0.78 - 0.12 * (p * 0.42).cos())) * 1.25;
                let dy2 = (y - (0.68 + 0.08 * (p * 0.50).sin())) * 1.20;
                let w1 = (1.0 - (dx1 * dx1 + dy1 * dy1)).max(0.0).powi(2) * 0.36 * breath;
                let w2 = (1.0 - (dx2 * dx2 + dy2 * dy2)).max(0.0).powi(2) * 0.24 * breath;
                let c1 = (44.0, 104.0, 224.0); // Deep Apple sapphire
                let c2 = (96.0, 82.0, 198.0);  // Muted twilight indigo
                (
                    (self.base_r as f32 + c1.0 * w1 + c2.0 * w2).min(255.0) as u8,
                    (self.base_g as f32 + c1.1 * w1 + c2.1 * w2).min(255.0) as u8,
                    (self.base_b as f32 + c1.2 * w1 + c2.2 * w2).min(255.0) as u8,
                )
            }
            ThemeKind::Aurora => {
                // Soft macOS dark wallpaper aura: deep ocean-teal drifting into soft slate-indigo (zero neon)
                let dx1 = (x - (0.20 + 0.15 * (p * 0.48).cos())) * 1.15;
                let dy1 = (y - (0.44 + 0.12 * (p * 0.52).sin())) * 1.15;
                let dx2 = (x - (0.80 + 0.12 * (p * 0.38).sin())) * 1.22;
                let dy2 = (y - (0.58 - 0.10 * (p * 0.46).cos())) * 1.18;
                let w1 = (1.0 - (dx1 * dx1 + dy1 * dy1)).max(0.0).powi(2) * 0.38 * breath;
                let w2 = (1.0 - (dx2 * dx2 + dy2 * dy2)).max(0.0).powi(2) * 0.26 * breath;
                let c1 = (24.0, 158.0, 148.0); // Deep calm oceanic teal
                let c2 = (82.0, 96.0, 208.0);  // Soft slate indigo
                (
                    (self.base_r as f32 + c1.0 * w1 + c2.0 * w2).min(255.0) as u8,
                    (self.base_g as f32 + c1.1 * w1 + c2.1 * w2).min(255.0) as u8,
                    (self.base_b as f32 + c1.2 * w1 + c2.2 * w2).min(255.0) as u8,
                )
            }
        }
    }

    #[inline(always)]
    fn sample_rim(&self, x: f32, y: f32, d: f32, s: f32) -> (f32, f32, f32, f32) {
        // Subtle, whisper-clean OLED glass hairline on every theme (ZERO harsh neon RGB borders!)
        let rim = (1.0 - ((d + 0.65 * s).abs() / (1.05 * s))).clamp(0.0, 1.0);
        let top_w = (1.0 - y * 0.55).clamp(0.45, 1.0);
        match self.kind {
            ThemeKind::Obsidian => {
                (238.0, 242.0, 250.0, rim * top_w * if self.lit { 0.11 } else { 0.075 })
            }
            ThemeKind::Ambient => {
                let neutral = (224.0, 232.0, 244.0);
                let idle_rim = lerp3((140.0, 184.0, 248.0), neutral, 0.45);
                let album_rim = lerp3(self.accent, neutral, (x * 0.80 + 0.20).clamp(0.0, 1.0));
                let col = lerp3(idle_rim, album_rim, self.ambient_mix);
                (col.0, col.1, col.2, rim * top_w * if self.lit { 0.24 } else { 0.16 })
            }
            ThemeKind::Midnight => {
                let col = lerp3((132.0, 174.0, 248.0), (186.0, 198.0, 244.0), x);
                (col.0, col.1, col.2, rim * top_w * if self.lit { 0.22 } else { 0.15 })
            }
            ThemeKind::Aurora => {
                let col = lerp3((112.0, 206.0, 198.0), (168.0, 182.0, 244.0), x);
                (col.0, col.1, col.2, rim * top_w * if self.lit { 0.22 } else { 0.15 })
            }
        }
    }
}

fn extract_album_accent(album_rgba: &Option<(u32, u32, Vec<u8>)>) -> (u8, u8, u8) {
    let Some((w, h, data)) = album_rgba else {
        return (178, 194, 255);
    };
    if *w == 0 || *h == 0 || data.len() < (*w * *h * 4) as usize {
        return (178, 194, 255);
    }
    let mut sum_r = 0.0f32;
    let mut sum_g = 0.0f32;
    let mut sum_b = 0.0f32;
    let mut sum_w = 0.0f32;
    let step_x = (*w / 8).max(1);
    let step_y = (*h / 8).max(1);
    for py in (0..*h).step_by(step_y as usize) {
        for px in (0..*w).step_by(step_x as usize) {
            let i = ((py * *w + px) * 4) as usize;
            let r = data[i] as f32;
            let g = data[i + 1] as f32;
            let b = data[i + 2] as f32;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let sat = if max_c > 1.0 { (max_c - min_c) / max_c } else { 0.0 };
            let lum = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
            let weight = (0.15 + sat * 2.2) * (1.0 - (lum - 0.55).abs().min(0.55));
            sum_r += r * weight;
            sum_g += g * weight;
            sum_b += b * weight;
            sum_w += weight;
        }
    }
    if sum_w <= 0.001 {
        return (178, 194, 255);
    }
    let mut r = sum_r / sum_w;
    let mut g = sum_g / sum_w;
    let mut b = sum_b / sum_w;
    let peak = r.max(g).max(b).max(1.0);
    if peak < 215.0 {
        let boost = 225.0 / peak;
        r = (r * boost).min(255.0);
        g = (g * boost).min(255.0);
        b = (b * boost).min(255.0);
    }
    r = (r * 0.86 + 255.0 * 0.14).min(255.0);
    g = (g * 0.86 + 255.0 * 0.14).min(255.0);
    b = (b * 0.86 + 255.0 * 0.14).min(255.0);
    (r as u8, g as u8, b as u8)
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Center,
    Right,
}

fn hit_check(pos: Option<(f32, f32)>, x: f32, y: f32, w: f32, h: f32) -> bool {
    pos.is_some_and(|(mx, my)| mx >= x && mx <= x + w && my >= y && my <= y + h)
}

fn format_clock(sec: f64) -> String {
    if sec <= 0.0 || sec.is_nan() {
        return "0:00".into();
    }
    let total = sec.floor() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

fn fill_path(pm: &mut Pixmap, path: &Path, col: (u8, u8, u8, u8)) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(col.0, col.1, col.2, col.3);
    paint.anti_alias = true;
    pm.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
}

fn stroke_path(pm: &mut Pixmap, path: &Path, col: (u8, u8, u8, u8), width: f32) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(col.0, col.1, col.2, col.3);
    paint.anti_alias = true;
    let stroke = Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    pm.stroke_path(path, &paint, &stroke, Transform::identity(), None);
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r_top: f32, r_bot: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let rt = r_top.min(w * 0.5).min(h * 0.5).max(0.0);
    let rb = r_bot.min(w * 0.5).min(h * 0.5).max(0.0);
    let k = 0.552_284_8_f32;
    let mut pb = PathBuilder::new();
    pb.move_to(x + rt, y);
    pb.line_to(x + w - rt, y);
    if rt > 0.0 {
        pb.cubic_to(x + w - rt * (1.0 - k), y, x + w, y + rt * (1.0 - k), x + w, y + rt);
    }
    pb.line_to(x + w, y + h - rb);
    if rb > 0.0 {
        pb.cubic_to(
            x + w,
            y + h - rb * (1.0 - k),
            x + w - rb * (1.0 - k),
            y + h,
            x + w - rb,
            y + h,
        );
    }
    pb.line_to(x + rb, y + h);
    if rb > 0.0 {
        pb.cubic_to(x + rb * (1.0 - k), y + h, x, y + h - rb * (1.0 - k), x, y + h - rb);
    }
    pb.line_to(x, y + rt);
    if rt > 0.0 {
        pb.cubic_to(x, y + rt * (1.0 - k), x + rt * (1.0 - k), y, x + rt, y);
    }
    pb.close();
    pb.finish()
}

pub fn decode_album_cover(raw: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory(raw).ok()?;
    let small = img.resize_to_fill(96, 96, image::imageops::FilterType::Triangle).to_rgba8();
    Some((small.width(), small.height(), small.into_raw()))
}

#[inline(always)]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline(always)]
fn shadow_gauss_lut() -> &'static [f32; 257] {
    static LUT: std::sync::OnceLock<[f32; 257]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| {
        let mut table = [0.0f32; 257];
        for (i, slot) in table.iter_mut().enumerate() {
            let t = (i as f32 / 256.0) * 3.0;
            *slot = (-0.5 * t * t).exp();
        }
        table
    })
}

#[inline(always)]
fn sd_capsule(
    px: f32,
    py: f32,
    mid_x: f32,
    mid_y: f32,
    py0: f32,
    half_w: f32,
    half_h: f32,
    rad: f32,
    ear_r: f32,
    notch: bool,
) -> f32 {
    let dx = (px - mid_x).abs();
    if notch && py < mid_y {
        let top = py0 - py;
        // Concave shoulder ears (inverted MacBook/Alcove fillets) blending seamlessly into the top bezel
        if ear_r > 0.5 && py < py0 + ear_r && dx <= half_w + ear_r {
            let ex = (half_w + ear_r) - dx;
            let ey = (py0 + ear_r) - py;
            let d_ear = ear_r - (ex * ex + ey * ey).sqrt();
            return d_ear.max(top);
        }
        let side = dx - half_w;
        if side > 0.0 && top > 0.0 {
            (side * side + top * top).sqrt()
        } else {
            side.max(top)
        }
    } else {
        let dy = (py - mid_y).abs();
        let qx = dx - (half_w - rad);
        let qy = dy - (half_h - rad);
        let out = if qx > 0.0 && qy > 0.0 {
            (qx * qx + qy * qy).sqrt()
        } else if qx > 0.0 {
            qx
        } else if qy > 0.0 {
            qy
        } else {
            0.0
        };
        let inn = qx.max(qy).min(0.0);
        out + inn - rad
    }
}

fn rgba_pixmap_to_bgra(pm: Pixmap, dpi: f32) -> CachedBgraLayer {
    let w = pm.width();
    let h = pm.height();
    let mut bgra = pm.take();
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    CachedBgraLayer { w, h, dpi, bgra }
}

#[allow(clippy::too_many_arguments)]
fn composite_layer_clipped(
    dst_bgra: &mut [u8],
    fb_w: u32,
    fb_h: u32,
    layer: &CachedBgraLayer,
    mid_x: f32,
    mid_y: f32,
    px0: f32,
    py0: f32,
    px1: f32,
    py1: f32,
    rad: f32,
    notch: bool,
    scale: f32,
    alpha: f32,
) {
    let sw = layer.w as f32;
    let sh = layer.h as f32;
    let half_w = (px1 - px0) * 0.5;
    let half_h = (py1 - py0) * 0.5;

    let scaled_w = sw * scale;
    let scaled_h = sh * scale;
    let lx0 = mid_x - scaled_w * 0.5;
    let ly0 = mid_y - scaled_h * 0.5;

    let min_x = lx0.max(px0 + 1.0).floor().max(0.0) as i32;
    let max_x = (lx0 + scaled_w).min(px1 - 1.0).ceil().min(fb_w as f32) as i32;
    let min_y = ly0.max(py0 + 1.0).floor().max(0.0) as i32;
    let max_y = (ly0 + scaled_h).min(py1 - 1.0).ceil().min(fb_h as f32) as i32;
    if min_x >= max_x || min_y >= max_y {
        return;
    }

    let inv_scale = 1.0 / scale;
    let stride = fb_w as usize * 4;
    let lw_i = layer.w as i32;
    let lh_i = layer.h as i32;
    let is_1to1 = (scale - 1.0).abs() < 0.002 && alpha >= 0.995;
    let a_q = (alpha * 256.0).round().clamp(0.0, 256.0) as u32;
    let fast_y0 = (py0 + if notch { 2.0 } else { rad + 1.5 }).ceil() as i32;
    let fast_y1 = (py1 - rad - 1.5).floor() as i32;
    if lw_i <= 0 || lh_i <= 0 || layer.bgra.len() < (layer.w as usize * layer.h as usize * 4) {
        return;
    }
    let safe_x0 = (px0 + rad + 1.5).ceil() as i32;
    let safe_x1 = (px1 - rad - 1.5).floor() as i32;
    let inner_y0 = (py0 + 2.0).ceil() as i32;
    let inner_y1 = (py1 - 2.0).floor() as i32;

    for y in min_y..max_y {
        let py = y as f32 + 0.5;
        let sy_f = (py - ly0) * inv_scale - 0.5;
        let sy0 = sy_f.floor() as i32;
        if sy0 < -1 || sy0 >= lh_i {
            continue;
        }
        let d_row = y as usize * stride;
        let in_safe_y = y >= fast_y0 && y < fast_y1;
        let in_inner_y = y >= inner_y0 && y < inner_y1;

        if is_1to1 {
            let sy = sy0.clamp(0, lh_i - 1) as usize;
            let s_row = sy * layer.w as usize * 4;
            let ox = lx0.round() as i32;
            for x in min_x..max_x {
                let sx = x - ox;
                if sx < 0 || sx >= lw_i {
                    continue;
                }
                let si = s_row + sx as usize * 4;
                let sa = layer.bgra[si + 3] as u32;
                if sa == 0 {
                    continue;
                }
                if !in_safe_y && !(in_inner_y && x >= safe_x0 && x < safe_x1) {
                    let d = sd_capsule(x as f32 + 0.5, py, mid_x, mid_y, py0, half_w, half_h, rad, 0.0, notch);
                    if d >= -0.8 {
                        continue;
                    }
                }
                let di = d_row + x as usize * 4;
                let inv = 255 - sa;
                dst_bgra[di] = (layer.bgra[si] as u32 + (dst_bgra[di] as u32 * inv) / 255).min(255) as u8;
                dst_bgra[di + 1] = (layer.bgra[si + 1] as u32 + (dst_bgra[di + 1] as u32 * inv) / 255).min(255) as u8;
                dst_bgra[di + 2] = (layer.bgra[si + 2] as u32 + (dst_bgra[di + 2] as u32 * inv) / 255).min(255) as u8;
            }
        } else {
            let fy = (sy_f - sy0 as f32).clamp(0.0, 1.0);
            let wy1 = (fy * 256.0) as u32;
            let wy0 = 256 - wy1;
            let r0 = sy0.clamp(0, lh_i - 1) as usize * layer.w as usize * 4;
            let r1 = (sy0 + 1).clamp(0, lh_i - 1) as usize * layer.w as usize * 4;

            let mut sx_f = ((min_x as f32 + 0.5) - lx0) * inv_scale - 0.5;
            for x in min_x..max_x {
                let cur_sx_f = sx_f;
                sx_f += inv_scale;
                let sx0 = cur_sx_f.floor() as i32;
                if sx0 < -1 || sx0 >= lw_i {
                    continue;
                }
                let clip_q = if in_safe_y || (in_inner_y && x >= safe_x0 && x < safe_x1) {
                    256u32
                } else {
                    let d = sd_capsule(x as f32 + 0.5, py, mid_x, mid_y, py0, half_w, half_h, rad, 0.0, notch);
                    if d >= -0.3 {
                        continue;
                    }
                    ((-0.3 - d).clamp(0.0, 1.0) * 256.0) as u32
                };

                let fx = (cur_sx_f - sx0 as f32).clamp(0.0, 1.0);
                let wx1 = (fx * 256.0) as u32;
                let wx0 = 256 - wx1;
                let c0 = sx0.clamp(0, lw_i - 1) as usize * 4;
                let c1 = (sx0 + 1).clamp(0, lw_i - 1) as usize * 4;

                let w00 = (wx0 * wy0) >> 8;
                let w10 = (wx1 * wy0) >> 8;
                let w01 = (wx0 * wy1) >> 8;
                let w11 = (wx1 * wy1) >> 8;

                let a0 = (layer.bgra[r0 + c0 + 3] as u32 * w00
                    + layer.bgra[r0 + c1 + 3] as u32 * w10
                    + layer.bgra[r1 + c0 + 3] as u32 * w01
                    + layer.bgra[r1 + c1 + 3] as u32 * w11)
                    >> 8;
                if a0 == 0 {
                    continue;
                }
                let eff_a = (a0 * a_q * clip_q) >> 16;
                if eff_a == 0 {
                    continue;
                }
                let b0 = (layer.bgra[r0 + c0] as u32 * w00
                    + layer.bgra[r0 + c1] as u32 * w10
                    + layer.bgra[r1 + c0] as u32 * w01
                    + layer.bgra[r1 + c1] as u32 * w11)
                    >> 8;
                let g0 = (layer.bgra[r0 + c0 + 1] as u32 * w00
                    + layer.bgra[r0 + c1 + 1] as u32 * w10
                    + layer.bgra[r1 + c0 + 1] as u32 * w01
                    + layer.bgra[r1 + c1 + 1] as u32 * w11)
                    >> 8;
                let r_c = (layer.bgra[r0 + c0 + 2] as u32 * w00
                    + layer.bgra[r0 + c1 + 2] as u32 * w10
                    + layer.bgra[r1 + c0 + 2] as u32 * w01
                    + layer.bgra[r1 + c1 + 2] as u32 * w11)
                    >> 8;

                let mul = (a_q * clip_q) >> 8;
                let sb = (b0 * mul) >> 8;
                let sg = (g0 * mul) >> 8;
                let sr = (r_c * mul) >> 8;
                let inv = 255 - eff_a.min(255);
                let di = d_row + x as usize * 4;
                dst_bgra[di] = (sb + (dst_bgra[di] as u32 * inv) / 255).min(255) as u8;
                dst_bgra[di + 1] = (sg + (dst_bgra[di + 1] as u32 * inv) / 255).min(255) as u8;
                dst_bgra[di + 2] = (sr + (dst_bgra[di + 2] as u32 * inv) / 255).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn morph_frame_fast_for_144hz() {
        let mut renderer = IslandRenderer::new();
        let mut vm = IslandViewModel::new(UiConfig::default());
        vm.expanded = true;
        let (lw, lh) = IslandRenderer::canvas_size(&vm, CanvasMode::Full);
        let fb_w = lw.round() as u32;
        let fb_h = lh.round() as u32;
        let mut buf = vec![0u8; (fb_w * fb_h * 4) as usize];
        let mut hits = Vec::new();
        renderer.compose_apple_frame_bgra(&vm, 1.0, CanvasMode::Full, &mut buf, fb_w, fb_h, &mut hits);
        let t0 = Instant::now();
        let frames = 60;
        for i in 0..frames {
            let p = (i as f32) / (frames as f32);
            vm.cur_w = IDLE_W + (EXPANDED_W - IDLE_W) * p;
            vm.cur_h = IDLE_H + (EXPANDED_H - IDLE_H) * p;
            vm.cur_r = 17.0 + (44.0 - 17.0) * p;
            renderer.compose_apple_frame_bgra(&vm, 1.0, CanvasMode::Full, &mut buf, fb_w, fb_h, &mut hits);
        }
        let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / frames as f64;
        println!("Apple morph avg frame time @1.0x: {avg_ms:.3} ms (144 Hz budget = 6.94 ms)");
        assert!(avg_ms < 25.0, "morph frame too slow: {avg_ms:.2}ms");

        let dpi = 1.25f32;
        let fb_w2 = (((lw * dpi).round() as u32) + 1) & !1;
        let fb_h2 = (lh * dpi).round() as u32;
        let mut buf2 = vec![0u8; (fb_w2 * fb_h2 * 4) as usize];
        renderer.reset_dirty_rect();
        renderer.compose_apple_frame_bgra(&vm, dpi, CanvasMode::Full, &mut buf2, fb_w2, fb_h2, &mut hits);
        let t1 = Instant::now();
        for i in 0..frames {
            let p = (i as f32) / (frames as f32);
            vm.cur_w = IDLE_W + (EXPANDED_W - IDLE_W) * p;
            vm.cur_h = IDLE_H + (EXPANDED_H - IDLE_H) * p;
            vm.cur_r = 17.0 + (44.0 - 17.0) * p;
            renderer.compose_apple_frame_bgra(&vm, dpi, CanvasMode::Full, &mut buf2, fb_w2, fb_h2, &mut hits);
        }
        let avg_ms_hidpi = t1.elapsed().as_secs_f64() * 1000.0 / frames as f64;
        println!("Apple morph avg frame time @1.25x: {avg_ms_hidpi:.3} ms (144 Hz budget = 6.94 ms)");
        let hidpi_limit = if cfg!(debug_assertions) { 80.0 } else { 16.0 };
        assert!(avg_ms_hidpi < hidpi_limit, "HiDPI morph frame too slow: {avg_ms_hidpi:.2}ms (limit {hidpi_limit}ms)");

        vm.media.available = true;
        vm.media.playing = true;
        vm.media.title = "Nights".into();
        vm.media.artist = "Frank Ocean".into();
        vm.media.position = 98.4;
        vm.media.duration = 307.0;
        vm.lyrics = vec![
            LyricLine { seconds: 90.0, text: "Round your city, round the clock".into(), words: Vec::new() },
            LyricLine { seconds: 96.0, text: "Everybody needs you right here tonight".into(), words: Vec::new() },
            LyricLine { seconds: 102.0, text: "No, you can't make everybody equal".into(), words: Vec::new() },
            LyricLine { seconds: 107.0, text: "Although you got beaucoup family".into(), words: Vec::new() },
        ];
        vm.lyric_active_idx = Some(1);
        vm.lyric_prev_idx = Some(0);
        vm.lyric_scroll = 0.28;
        let (ew, eh, er) = vm.expanded_size();
        vm.cur_w = ew;
        vm.cur_h = eh;
        vm.cur_r = er;
        let t2 = Instant::now();
        for i in 0..30 {
            vm.media.position = 96.0 + (i as f64) * 0.18;
            vm.lyric_scroll = (0.35 - i as f32 * 0.012).max(0.0);
            renderer.invalidate_expanded();
            renderer.compose_apple_frame_bgra(&vm, dpi, CanvasMode::Full, &mut buf2, fb_w2, fb_h2, &mut hits);
        }
        let avg_lyric_ms = t2.elapsed().as_secs_f64() * 1000.0 / 30.0;
        println!("Apple Sing Lyrics full redraw @1.25x: {avg_lyric_ms:.3} ms (60 Hz = 16.67 ms, 120 Hz = 8.33 ms)");
        let lyric_limit = if cfg!(debug_assertions) { 120.0 } else { 16.0 };
        assert!(avg_lyric_ms < lyric_limit, "Apple Sing lyric redraw too slow: {avg_lyric_ms:.2}ms (limit {lyric_limit}ms)");
    }

    #[test]
    fn hud_and_voice_from_mini_width_never_panics() {
        let mut renderer = IslandRenderer::new();
        let mut hits = Vec::new();
        let huds = [
            HudKind::Volume { pct: 42, muted: false },
            HudKind::Volume { pct: 0, muted: true },
            HudKind::Brightness { pct: 75 },
            HudKind::Charger { pct: 88, charging: true },
            HudKind::AudioDevice {
                name: "AirPods Pro".into(),
                is_bluetooth: true,
                battery_pct: Some(85),
            },
        ];
        let widths = [48.0f32, 72.0, 78.0, 84.0, 110.0, 248.0];
        let heights = [9.0f32, 12.0, 24.0, 38.0];

        for hud in &huds {
            for &w in &widths {
                for &h in &heights {
                    let mut vm = IslandViewModel::new(UiConfig::default());
                    vm.peek_retracted = true;
                    vm.cur_w = w;
                    vm.cur_h = h;
                    vm.cur_r = 18.0;
                    vm.hud = Some(hud.clone());
                    let (lw, lh) = IslandRenderer::canvas_size(&vm, CanvasMode::Compact);
                    let fb_w = ((lw * 1.25).round() as u32).max(16);
                    let fb_h = ((lh * 1.25).round() as u32).max(16);
                    let mut buf = vec![0u8; (fb_w * fb_h * 4) as usize];
                    renderer.invalidate_all();
                    renderer.reset_dirty_rect();
                    renderer.compose_apple_frame_bgra(
                        &vm,
                        1.25,
                        CanvasMode::Compact,
                        &mut buf,
                        fb_w,
                        fb_h,
                        &mut hits,
                    );
                }
            }
        }

        for state in [
            VoiceUiState::Recording { elapsed_sec: 1.4, level: 0.65 },
            VoiceUiState::Transcribing,
            VoiceUiState::Installing { pct: 48, stage: "model".into() },
        ] {
            let mut vm = IslandViewModel::new(UiConfig::default());
            vm.peek_retracted = true;
            vm.cur_w = 78.0;
            vm.cur_h = 12.0;
            vm.cur_r = 18.0;
            vm.voice_state = state;
            let (lw, lh) = IslandRenderer::canvas_size(&vm, CanvasMode::Compact);
            let fb_w = ((lw * 1.25).round() as u32).max(16);
            let fb_h = ((lh * 1.25).round() as u32).max(16);
            let mut buf = vec![0u8; (fb_w * fb_h * 4) as usize];
            renderer.invalidate_all();
            renderer.reset_dirty_rect();
            renderer.compose_apple_frame_bgra(
                &vm,
                1.25,
                CanvasMode::Compact,
                &mut buf,
                fb_w,
                fb_h,
                &mut hits,
            );
        }
    }

    #[test]
    fn ambient_color_dissolves_smoothly_without_mid_skip_flash() {
        let mut vm = IslandViewModel::new(UiConfig::default());
        vm.media.available = true;
        // Song A: vibrant red cover
        let red_cover: Vec<u8> = [235u8, 42, 48, 255].repeat(64);
        vm.album_rgba = Some((8, 8, red_cover));
        vm.sync_album_accent_target(true);
        let red_target = vm.ambient_accent_cur;
        assert!(red_target.0 > red_target.2 + 80.0);

        // Mid-skip cover gap (media.available = true, album_rgba = None) must NOT snap to idle blue
        vm.album_rgba = None;
        vm.sync_album_accent_target(false);
        assert!(!vm.is_accent_transitioning());
        assert_eq!(vm.ambient_accent_target, red_target);

        // Song B: vibrant cyan cover arrives -> must smoothly interpolate, not 1-frame snap
        let cyan_cover: Vec<u8> = [28u8, 210, 232, 255].repeat(64);
        vm.album_rgba = Some((8, 8, cyan_cover));
        vm.sync_album_accent_target(false);
        assert!(vm.is_accent_transitioning());
        let cyan_target = vm.ambient_accent_target;
        assert!(cyan_target.2 > cyan_target.0 + 80.0);

        // Single 16ms frame advances partially, not full snap
        assert!(vm.advance_accent_anim(0.016));
        assert!(vm.ambient_accent_cur.0 < red_target.0);
        assert!(vm.ambient_accent_cur.0 > cyan_target.0);
        assert!(vm.is_accent_transitioning());

        // After ~1.8s of 16ms frames it settles cleanly to target
        for _ in 0..120 {
            vm.advance_accent_anim(0.016);
        }
        assert!(!vm.is_accent_transitioning());
        assert_eq!(vm.ambient_accent_cur, cyan_target);
    }

    #[test]
    fn hidpi_3k_200pct_and_250pct_render_and_hits_aligned() {
        let mut renderer = IslandRenderer::new();
        let mut hits = Vec::new();
        for dpi in [2.0f32, 2.5f32] {
            let mut vm = IslandViewModel::new(UiConfig::default());
            vm.expanded = true;
            vm.active_tab = Tab::Settings;
            let (ew, eh, er) = vm.expanded_size();
            vm.cur_w = ew;
            vm.cur_h = eh;
            vm.cur_r = er;
            let (lw, lh) = IslandRenderer::canvas_size(&vm, CanvasMode::Full);
            assert!(lh <= 440.0, "CanvasMode::Full height must stay compact for 3K/HiDPI: {lh}");
            let fb_w = (((lw * dpi).round() as u32).max(16) + 1) & !1;
            let fb_h = ((lh * dpi).round() as u32).max(16);
            let mut buf = vec![0u8; (fb_w * fb_h * 4) as usize];
            renderer.invalidate_all();
            renderer.reset_dirty_rect();
            renderer.compose_apple_frame_bgra(&vm, dpi, CanvasMode::Full, &mut buf, fb_w, fb_h, &mut hits);
            assert!(hits.len() >= 10, "expanded Settings tab at {dpi}x DPI must expose clickable hits");
            let (cx, cy, cw, ch) = IslandRenderer::capsule_rect(&vm, CanvasMode::Full);
            for h in &hits {
                assert!(
                    h.x >= cx - 2.0 && h.x + h.w <= cx + cw + 2.0 && h.y >= cy - 2.0 && h.y + h.h <= cy + ch + 2.0,
                    "hit {:?} out of capsule bounds at {dpi}x DPI",
                    h.action
                );
            }
        }
    }
}
