#![allow(dead_code)]
use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::updater::DEFAULT_UPDATE_REPO;
use crate::win_system::LocalTime;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TodoItem {
    #[serde(alias = "Title", default)]
    pub title: String,
    #[serde(alias = "Done", default)]
    pub done: bool,
    #[serde(alias = "Daily", default)]
    pub daily: bool,
    #[serde(alias = "Day", default)]
    pub day: Option<String>,
    #[serde(alias = "Time", default)]
    pub time: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    #[serde(alias = "Language")]
    pub language: String,
    #[serde(alias = "NotchMode")]
    pub notch_mode: bool,
    #[serde(alias = "FullscreenAutoHide")]
    pub fullscreen_auto_hide: bool,
    #[serde(alias = "Silent")]
    pub silent: bool,
    #[serde(alias = "AutoBreak")]
    pub auto_break: bool,
    #[serde(alias = "AutoLyrics")]
    pub auto_lyrics: bool,
    #[serde(alias = "AutoPeek")]
    pub auto_peek: bool,
    #[serde(alias = "AutoStart")]
    pub auto_start: bool,
    #[serde(alias = "HudOsd")]
    pub hud_osd: bool,
    #[serde(alias = "ShowSysPill")]
    pub show_sys_pill: bool,
    #[serde(alias = "Onboarded")]
    pub onboarded: bool,
    #[serde(default)]
    pub last_seen_version: String,
    #[serde(alias = "FocusMinutes")]
    pub focus_minutes: i32,
    #[serde(alias = "WaterMinutes")]
    pub water_minutes: i32,
    #[serde(alias = "EyeMinutes")]
    pub eye_minutes: i32,
    #[serde(alias = "WaterDate")]
    pub water_date: String,
    #[serde(alias = "WaterGlasses")]
    pub water_glasses: i32,
    #[serde(alias = "City")]
    pub city: String,
    #[serde(alias = "PrayerAlert")]
    pub prayer_alert: bool,
    #[serde(alias = "UpdateRepo")]
    pub update_repo: String,
    #[serde(alias = "DismissedUpdateVersion", default)]
    pub dismissed_update_version: String,
    #[serde(alias = "SavedPairingKey", default)]
    pub saved_pairing_key: String,
    #[serde(alias = "SavedDirectSsid", default)]
    pub saved_direct_ssid: String,
    #[serde(alias = "SavedDirectPass", default)]
    pub saved_direct_pass: String,
    #[serde(alias = "MonitorMode", default = "default_monitor_mode")]
    pub monitor_mode: String,
    #[serde(alias = "ShowClockIdle", default = "default_true")]
    pub show_clock_idle: bool,
    #[serde(alias = "ClockShowDate", default)]
    pub clock_show_date: bool,
    #[serde(alias = "ShowDownloadsPill", default = "default_true")]
    pub show_downloads_pill: bool,
    #[serde(alias = "MirrorPcNotifications", default = "default_true")]
    pub mirror_pc_notifications: bool,
    #[serde(alias = "LyricsTranslate", default)]
    pub lyrics_translate: bool,
    #[serde(default = "default_true")]
    pub lyric_karaoke: bool,
    #[serde(alias = "LyricGlobalOffset", default)]
    pub lyric_global_offset: f64,
    #[serde(alias = "SnoozedUpdateUntil", default)]
    pub snoozed_update_until: u64,
    #[serde(alias = "GlassTheme", default = "default_glass_theme")]
    pub glass_theme: String,
    #[serde(default = "default_ai_provider")]
    pub ai_provider: String,
    #[serde(default)]
    pub ai_api_key: String,
    #[serde(default)]
    pub ai_model: String,
    #[serde(alias = "Todos")]
    pub todos: Vec<TodoItem>,
}

fn default_monitor_mode() -> String {
    "primary".into()
}

fn default_glass_theme() -> String {
    "obsidian".into()
}

fn default_ai_provider() -> String {
    "gemini".into()
}

pub const GLASS_THEMES: [&str; 4] = [
    "obsidian",
    "ambient",
    "midnight",
    "aurora",
];

pub fn normalize_glass_theme(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ambient" | "album" | "adaptive" | "dynamic" => "ambient",
        "midnight" | "lunar" | "ocean" | "moon" | "blue" => "midnight",
        "aurora" | "prism" | "glass" | "smoked" | "teal" | "eclipse" => "aurora",
        _ => "obsidian",
    }
}

pub fn next_glass_theme(current: &str) -> &'static str {
    let cur = normalize_glass_theme(current);
    let idx = GLASS_THEMES.iter().position(|&t| t == cur).unwrap_or(0);
    GLASS_THEMES[(idx + 1) % GLASS_THEMES.len()]
}

fn default_true() -> bool {
    true
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            language: "id".into(),
            notch_mode: false,
            fullscreen_auto_hide: true,
            silent: false,
            auto_break: true,
            auto_lyrics: true,
            auto_peek: false,
            auto_start: true,
            hud_osd: true,
            show_sys_pill: false,
            onboarded: false,
            last_seen_version: String::new(),
            focus_minutes: 25,
            water_minutes: 0,
            eye_minutes: 0,
            water_date: String::new(),
            water_glasses: 0,
            city: "jakarta".into(),
            prayer_alert: false,
            update_repo: DEFAULT_UPDATE_REPO.into(),
            dismissed_update_version: String::new(),
            saved_pairing_key: String::new(),
            saved_direct_ssid: String::new(),
            saved_direct_pass: String::new(),
            monitor_mode: default_monitor_mode(),
            show_clock_idle: true,
            clock_show_date: false,
            show_downloads_pill: true,
            mirror_pc_notifications: true,
            lyrics_translate: false,
            lyric_karaoke: true,
            lyric_global_offset: 0.0,
            snoozed_update_until: 0,
            glass_theme: default_glass_theme(),
            ai_provider: default_ai_provider(),
            ai_api_key: String::new(),
            ai_model: String::new(),
            todos: Vec::new(),
        }
    }
}

impl UiConfig {
    pub fn load(dir: &Path) -> Self {
        let primary = dir.join("lunare-ui.json");
        let legacy = dir.join("reyland-ui.json");
        let src = if primary.exists() { primary } else { legacy };
        let Ok(raw) = std::fs::read_to_string(&src) else {
            return Self::default();
        };
        let mut cfg: UiConfig = serde_json::from_str(&raw).unwrap_or_default();
        let prev_repo = cfg.update_repo.clone();
        cfg.normalize();
        if cfg.update_repo != prev_repo {
            let _ = cfg.save(dir);
        }
        cfg
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        use std::io::Write;
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("lunare-ui.{}.next", uuid::Uuid::new_v4().simple()));
        let data = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&data)?;
            let _ = f.sync_data();
        }
        let dst = dir.join("lunare-ui.json");
        let mut last_err = None;
        for _ in 0..3 {
            match std::fs::rename(&tmp, &dst) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    last_err = Some(e);
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
            }
        }
        let _ = std::fs::remove_file(&tmp);
        Err(last_err.unwrap_or_else(|| std::io::Error::other("rename failed")))
    }

    pub fn normalize(&mut self) {
        if self.language != "en" && self.language != "id" {
            self.language = "id".into();
        }
        self.focus_minutes = self.focus_minutes.clamp(1, 180);
        if !self.lyric_global_offset.is_finite() {
            self.lyric_global_offset = 0.0;
        }
        self.lyric_global_offset = self.lyric_global_offset.clamp(-5.0, 5.0);
        self.water_minutes = self.water_minutes.clamp(0, 1440);
        self.eye_minutes = self.eye_minutes.clamp(0, 1440);
        if find_city(&self.city).is_none() {
            self.city = "jakarta".into();
        }
        // Security: always lock update_repo to the official Luna Land repository
        let repo_trim = self.update_repo.trim();
        if !repo_trim.eq_ignore_ascii_case(DEFAULT_UPDATE_REPO) {
            self.update_repo = DEFAULT_UPDATE_REPO.into();
        }
        let mm = self.monitor_mode.trim().to_ascii_lowercase();
        let valid_mon = mm == "primary"
            || mm == "cursor"
            || mm.parse::<usize>().is_ok_and(|n| (1..=16).contains(&n));
        self.monitor_mode = if valid_mon { mm } else { default_monitor_mode() };
        self.glass_theme = normalize_glass_theme(&self.glass_theme).into();
        for todo in &mut self.todos {
            if let Some(d) = &todo.day {
                if d.len() > 10 && d.is_char_boundary(10) && d.contains('T') {
                    todo.day = Some(d[..10].to_string());
                } else if d.starts_with("/Date(") {
                    todo.day = parse_ms_json_date(d);
                }
            }
        }
    }

    pub fn is_en(&self) -> bool {
        self.language == "en"
    }

    /// Returns a copy safe for JSON export or HTTP API responses with all local secrets stripped.
    pub fn export_sanitized(&self) -> Self {
        let mut out = self.clone();
        out.ai_api_key.clear();
        out.saved_pairing_key.clear();
        out.saved_direct_ssid.clear();
        out.saved_direct_pass.clear();
        out
    }

    pub fn ensure_saved_pairing_key(&mut self, dir: &Path) -> String {
        if self.saved_pairing_key.trim().len() < 16 {
            self.saved_pairing_key = uuid::Uuid::new_v4().simple().to_string();
            let _ = self.save(dir);
        }
        self.saved_pairing_key.clone()
    }

    pub fn ensure_saved_direct_creds(&mut self, dir: &Path) -> (String, String) {
        let mut changed = false;
        if self.saved_direct_ssid.trim().is_empty() {
            let tag = &uuid::Uuid::new_v4().simple().to_string()[..4].to_uppercase();
            self.saved_direct_ssid = format!("DIRECT-LL-LunaLand-{tag}");
            changed = true;
        }
        if self.saved_direct_pass.trim().len() < 8 {
            let raw = uuid::Uuid::new_v4().simple().to_string();
            self.saved_direct_pass = format!("Luna{}", &raw[..6]);
            changed = true;
        }
        if changed {
            let _ = self.save(dir);
        }
        (self.saved_direct_ssid.clone(), self.saved_direct_pass.clone())
    }

    pub fn reset_saved_pairing(&mut self, dir: &Path) -> String {
        self.saved_pairing_key = uuid::Uuid::new_v4().simple().to_string();
        let tag = &uuid::Uuid::new_v4().simple().to_string()[..4].to_uppercase();
        self.saved_direct_ssid = format!("DIRECT-LL-LunaLand-{tag}");
        let raw = uuid::Uuid::new_v4().simple().to_string();
        self.saved_direct_pass = format!("Luna{}", &raw[..6]);
        let _ = self.save(dir);
        self.saved_pairing_key.clone()
    }
}

fn parse_ms_json_date(raw: &str) -> Option<String> {
    let inner = raw.strip_prefix("/Date(")?.strip_suffix(")/")?;
    let ms_str = inner.split(['+', '-']).next()?;
    let ms: i64 = ms_str.parse().ok()?;
    let secs = ms.div_euclid(1000) + 7 * 3600;
    let days = secs.div_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    (y as i32, m as u32, d as u32)
}

pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let m = m.clamp(1, 12);
    let d = d.clamp(1, 31);
    let y = y as i64 - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = m as u64;
    let d = d as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe as i64 - 719468
}

pub fn shift_iso_date(iso: &str, delta_days: i64) -> String {
    let parts: Vec<i32> = iso.split('-').filter_map(|p| p.parse().ok()).collect();
    if parts.len() != 3 {
        return iso.to_string();
    }
    let days = days_from_civil(parts[0], parts[1] as u32, parts[2] as u32) + delta_days;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn format_display_date(iso: &str, en: bool) -> String {
    let parts: Vec<i32> = iso.split('-').filter_map(|p| p.parse().ok()).collect();
    if parts.len() != 3 {
        return iso.to_string();
    }
    let (y, m, d) = (parts[0], parts[1] as usize, parts[2]);
    let days = days_from_civil(y, m as u32, d as u32);
    let dow = ((days + 4).rem_euclid(7)) as usize;
    let days_id = ["Min", "Sen", "Sel", "Rab", "Kam", "Jum", "Sab"];
    let days_en = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let mon_id = ["", "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"];
    let mon_en = ["", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let day_name = if en { days_en[dow] } else { days_id[dow] };
    let mon_name = if en {
        mon_en.get(m).copied().unwrap_or("")
    } else {
        mon_id.get(m).copied().unwrap_or("")
    };
    format!("{day_name}, {d} {mon_name} {y}")
}

#[derive(Clone, Copy)]
pub struct CitySpec {
    pub key: &'static str,
    pub label: &'static str,
    pub lat: f64,
    pub lon: f64,
    pub tz_hours: f64,
}

pub const CITIES: &[CitySpec] = &[
    CitySpec { key: "jakarta", label: "Jakarta", lat: -6.18, lon: 106.83, tz_hours: 7.0 },
    CitySpec { key: "bandung", label: "Bandung", lat: -6.92, lon: 107.62, tz_hours: 7.0 },
    CitySpec { key: "yogyakarta", label: "Yogyakarta", lat: -7.80, lon: 110.37, tz_hours: 7.0 },
    CitySpec { key: "surabaya", label: "Surabaya", lat: -7.26, lon: 112.75, tz_hours: 7.0 },
    CitySpec { key: "medan", label: "Medan", lat: 3.59, lon: 98.67, tz_hours: 7.0 },
    CitySpec { key: "makassar", label: "Makassar", lat: -5.15, lon: 119.43, tz_hours: 8.0 },
    CitySpec { key: "denpasar", label: "Denpasar", lat: -8.65, lon: 115.22, tz_hours: 8.0 },
    CitySpec { key: "jayapura", label: "Jayapura", lat: -2.53, lon: 140.72, tz_hours: 9.0 },
];

pub fn find_city(key: &str) -> Option<&'static CitySpec> {
    CITIES.iter().find(|c| c.key == key)
}

pub fn next_city(current: &str) -> &'static CitySpec {
    let idx = CITIES.iter().position(|c| c.key == current).unwrap_or(0);
    &CITIES[(idx + 1) % CITIES.len()]
}

#[derive(Clone, Debug)]
pub struct PrayerSchedule {
    pub city_label: &'static str,
    pub slots: [(&'static str, i32); 6],
    pub next_index: Option<usize>,
    pub next_diff_min: i32,
}

pub fn compute_prayer_schedule(city_key: &str, utc: LocalTime, en: bool) -> PrayerSchedule {
    let city = find_city(city_key).unwrap_or(&CITIES[0]);
    let utc_total_min = (utc.hour as i32) * 60 + (utc.minute as i32);
    let city_total_min = utc_total_min + (city.tz_hours as i32) * 60;
    let day_shift = city_total_min.div_euclid(1440);
    let now_min = city_total_min.rem_euclid(1440);
    let day_of_year = ((utc.day_of_year as i32 - 1 + day_shift).rem_euclid(365)) as f64;

    let gamma = 2.0 * std::f64::consts::PI * day_of_year / 365.0;
    let decl = 0.006918 - 0.399912 * gamma.cos() + 0.070257 * gamma.sin()
        - 0.006758 * (2.0 * gamma).cos()
        + 0.000907 * (2.0 * gamma).sin()
        - 0.002697 * (3.0 * gamma).cos()
        + 0.00148 * (3.0 * gamma).sin();
    let eq = 229.18
        * (0.000075 + 0.001868 * gamma.cos() - 0.032077 * gamma.sin()
            - 0.014615 * (2.0 * gamma).cos()
            - 0.040849 * (2.0 * gamma).sin());
    let rad = std::f64::consts::PI / 180.0;
    let phi = city.lat * rad;
    let noon = 720.0 - 4.0 * city.lon - eq + 60.0 * city.tz_hours;

    let offset = |alt: f64| -> f64 {
        let cos = ((alt * rad).sin() - phi.sin() * decl.sin()) / (phi.cos() * decl.cos());
        cos.clamp(-1.0, 1.0).acos() * 4.0 / rad
    };
    let asr_alt = (1.0 / (1.0 + (phi - decl).abs().tan())).atan() / rad;

    let names = if en {
        ["Fajr", "Sunrise", "Dhuhr", "Asr", "Maghrib", "Isha"]
    } else {
        ["Subuh", "Terbit", "Zuhur", "Asar", "Magrib", "Isya"]
    };
    let mins = [
        (noon - offset(-20.0)).round() as i32,
        (noon - offset(-0.833)).round() as i32,
        noon.round() as i32,
        (noon + offset(asr_alt)).round() as i32,
        (noon + offset(-0.833)).round() as i32,
        (noon + offset(-18.0)).round() as i32,
    ];
    let mut slots = [("", 0); 6];
    let mut next_index = None;
    let mut next_diff_min = 0;
    for i in 0..6 {
        let m = mins[i].rem_euclid(1440);
        slots[i] = (names[i], m);
        if next_index.is_none() && i != 1 && m >= now_min {
            next_index = Some(i);
            next_diff_min = m - now_min;
        }
    }
    PrayerSchedule {
        city_label: city.label,
        slots,
        next_index,
        next_diff_min,
    }
}

#[derive(Clone, Debug)]
pub struct LyricWord {
    pub start: f64,
    pub end: f64,
    pub char_start: usize,
    pub char_end: usize,
}

#[derive(Clone, Debug)]
pub struct LyricLine {
    pub seconds: f64,
    pub text: String,
    pub words: Vec<LyricWord>,
}

impl LyricLine {
    /// Returns exact 0.0..=1.0 character-proportional karaoke progress.
    /// Uses true millisecond word timestamps (NetEase YRC / Enhanced LRC) when available,
    /// falling back to smooth line-duration interpolation for plain LRC.
    pub fn karaoke_progress(&self, t: f64, next_start: f64) -> f32 {
        if !self.words.is_empty() {
            let total_chars = self.words.last().map(|w| w.char_end).unwrap_or(1).max(1) as f64;
            if t <= self.words[0].start {
                return 0.0;
            }
            for w in &self.words {
                if t < w.start {
                    return (w.char_start as f64 / total_chars).clamp(0.0, 1.0) as f32;
                }
                if t <= w.end {
                    let span = (w.end - w.start).max(0.04);
                    let frac = ((t - w.start) / span).clamp(0.0, 1.0);
                    let pos = w.char_start as f64 + (w.char_end - w.char_start) as f64 * frac;
                    return (pos / total_chars).clamp(0.0, 1.0) as f32;
                }
            }
            return 1.0;
        }
        let dur = (next_start - self.seconds).clamp(0.75, 12.0);
        let sweep_dur = (dur * 0.88).clamp(0.65, 9.5);
        ((t - self.seconds) / sweep_dur).clamp(0.0, 1.0) as f32
    }
}

fn strip_enhanced_lrc_tags(raw: &str) -> String {
    if !raw.contains('<') {
        return raw.trim().to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(a) = rest.find('<') {
        out.push_str(&rest[..a]);
        let after = &rest[a + 1..];
        if let Some(b) = after.find('>') {
            let inner = after[..b].trim();
            let is_time_tag = inner.contains(':')
                && inner
                    .chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, ':' | '.' | ' '));
            if is_time_tag {
                rest = &after[b + 1..];
                continue;
            }
        }
        out.push('<');
        rest = after;
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Helper: find the byte index of the next NetEase YRC word tag `(digits,digits,...)` in `s`.
fn find_next_yrc_tag(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            if let Some(rel_close) = s[i + 1..].find(')') {
                let inner = &s[i + 1..i + 1 + rel_close];
                let mut parts = inner.split(',');
                let p1 = parts.next().map(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())).unwrap_or(false);
                let p2 = parts.next().map(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())).unwrap_or(false);
                if p1 && p2 {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

/// Parse NetEase YRC word-by-word karaoke format:
/// `[line_start_ms,line_dur_ms](word_start_ms,word_dur_ms,0)word...`
pub fn parse_yrc(raw: &str) -> Vec<LyricLine> {
    let mut out = Vec::new();
    for line in raw.trim_start_matches('\u{FEFF}').lines() {
        let s = line.trim();
        let Some(after_open) = s.strip_prefix('[') else {
            continue;
        };
        let Some(close) = after_open.find(']') else {
            continue;
        };
        let header = &after_open[..close];
        let Some((ms_s, dur_s)) = header.split_once(',') else {
            continue;
        };
        let (Ok(line_ms), Ok(_line_dur)) = (ms_s.trim().parse::<f64>(), dur_s.trim().parse::<f64>()) else {
            continue;
        };
        if !line_ms.is_finite() || line_ms < 0.0 {
            continue;
        }
        let mut rest = &after_open[close + 1..];
        let mut full_text = String::new();
        let mut words: Vec<LyricWord> = Vec::new();
        let mut char_idx = 0usize;

        while let Some(paren_open) = find_next_yrc_tag(rest) {
            let prefix = &rest[..paren_open];
            if !prefix.is_empty() {
                char_idx += prefix.chars().count();
                full_text.push_str(prefix);
            }
            let after_p = &rest[paren_open + 1..];
            let Some(paren_close) = after_p.find(')') else {
                break;
            };
            let meta = &after_p[..paren_close];
            let mut parts = meta.split(',');
            let w_start = parts.next().and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite());
            let w_dur = parts.next().and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite());
            let after_meta = &after_p[paren_close + 1..];
            let next_p = find_next_yrc_tag(after_meta).unwrap_or(after_meta.len());
            let seg = &after_meta[..next_p];
            rest = &after_meta[next_p..];

            if let (Some(ws), Some(wd)) = (w_start, w_dur) {
                let seg_chars = seg.chars().count();
                if seg_chars > 0 {
                    let start_sec = (ws / 1000.0).max(0.0);
                    let end_sec = ((ws + wd.max(20.0)) / 1000.0).max(start_sec + 0.02);
                    words.push(LyricWord {
                        start: start_sec,
                        end: end_sec,
                        char_start: char_idx,
                        char_end: char_idx + seg_chars,
                    });
                    full_text.push_str(seg);
                    char_idx += seg_chars;
                }
            }
        }

        let trimmed_start = full_text.trim_start();
        let lead_chars = full_text[..(full_text.len() - trimmed_start.len())].chars().count();
        let trimmed = trimmed_start.trim_end().to_string();
        if !trimmed.is_empty() {
            let max_chars = trimmed.chars().count();
            for w in &mut words {
                w.char_start = w.char_start.saturating_sub(lead_chars).min(max_chars);
                w.char_end = w.char_end.saturating_sub(lead_chars).min(max_chars);
            }
            words.retain(|w| w.char_end > w.char_start);
            out.push(LyricLine {
                seconds: (line_ms / 1000.0).max(0.0),
                text: trimmed,
                words,
            });
        }
    }
    out.sort_by(|a, b| a.seconds.total_cmp(&b.seconds));
    out
}

pub fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    // Auto-detect NetEase YRC word-by-word karaoke format
    if raw.contains("](") {
        let yrc_lines = parse_yrc(raw);
        if !yrc_lines.is_empty() {
            return yrc_lines;
        }
    }
    let mut out = Vec::new();
    let mut offset_ms = 0.0f64;

    for line in raw.trim_start_matches('\u{FEFF}').lines() {
        let mut rest = line.trim();
        let mut stamps = Vec::new();
        while let Some(after_open) = rest.strip_prefix('[') {
            let Some(close) = after_open.find(']') else {
                break;
            };
            let tag = after_open[..close].trim();
            if let Some(rest_off) = tag.get(..7).filter(|p| p.eq_ignore_ascii_case("offset:")).and_then(|_| tag.get(7..)) {
                if let Ok(ms) = rest_off.trim().parse::<f64>() {
                    if ms.is_finite() {
                        offset_ms = ms;
                    }
                }
            } else if let Some((min_s, sec_raw)) = tag.split_once(':') {
                let sec_norm = sec_raw.replace(':', ".");
                if let (Ok(m), Ok(s)) = (min_s.trim().parse::<f64>(), sec_norm.trim().parse::<f64>()) {
                    let t = m * 60.0 + s;
                    if t.is_finite() && t >= 0.0 {
                        stamps.push(t);
                    }
                }
            }
            rest = after_open[close + 1..].trim_start();
        }
        let text = strip_enhanced_lrc_tags(rest);
        if !stamps.is_empty() {
            for seconds in stamps {
                out.push(LyricLine {
                    seconds,
                    text: text.clone(),
                    words: Vec::new(),
                });
            }
        }
    }

    if offset_ms.abs() > 0.5 {
        let shift = offset_ms / 1000.0;
        for item in &mut out {
            item.seconds = (item.seconds - shift).max(0.0);
        }
    }

    out.sort_by(|a, b| a.seconds.total_cmp(&b.seconds));
    while out.first().is_some_and(|l| l.text.is_empty()) {
        out.remove(0);
    }
    let mut cleaned: Vec<LyricLine> = Vec::with_capacity(out.len());
    for item in out {
        if item.text.is_empty() && cleaned.last().is_some_and(|p| p.text.is_empty()) {
            continue;
        }
        cleaned.push(item);
    }
    while cleaned.last().is_some_and(|l| l.text.is_empty()) {
        cleaned.pop();
    }
    cleaned
}

pub fn parse_ics(raw: &str, tz_offset_hours: i32) -> Vec<TodoItem> {
    let mut unfolded = String::with_capacity(raw.len());
    for line in raw.replace("\r\n", "\n").replace('\r', "\n").lines() {
        if line.starts_with(' ') || line.starts_with('\t') {
            unfolded.push_str(line.trim_start());
        } else {
            if !unfolded.is_empty() {
                unfolded.push('\n');
            }
            unfolded.push_str(line);
        }
    }
    let mut items = Vec::new();
    for block in unfolded.split("BEGIN:VEVENT").skip(1) {
        let body = block.split("END:VEVENT").next().unwrap_or("");
        let mut title = String::new();
        let mut start_val = String::new();
        for line in body.lines() {
            let upper = line.to_ascii_uppercase();
            if upper.starts_with("SUMMARY") {
                if let Some((_, val)) = line.split_once(':') {
                    title = val.trim().replace("\\,", ",").replace("\\n", " ");
                }
            } else if upper.starts_with("DTSTART") {
                if let Some((_, val)) = line.split_once(':') {
                    start_val = val.trim().to_string();
                }
            }
        }
        if title.is_empty() || start_val.len() < 8 || !start_val.is_ascii() {
            continue;
        }
        let Ok(y) = start_val[0..4].parse::<i32>() else { continue };
        let Ok(m) = start_val[4..6].parse::<u32>() else { continue };
        let Ok(d) = start_val[6..8].parse::<u32>() else { continue };
        let mut days = days_from_civil(y, m, d);
        let mut time = None;
        if start_val.len() >= 15 && start_val.as_bytes()[8] == b'T' {
            if let (Ok(hh), Ok(mm)) = (start_val[9..11].parse::<i32>(), start_val[11..13].parse::<i32>()) {
                let mut total_min = hh * 60 + mm;
                if start_val.ends_with('Z') {
                    total_min += tz_offset_hours * 60;
                    days += total_min.div_euclid(1440) as i64;
                    total_min = total_min.rem_euclid(1440);
                }
                time = Some(format!("{:02}:{:02}", total_min / 60, total_min % 60));
            }
        }
        let (fy, fm, fd) = civil_from_days(days);
        items.push(TodoItem {
            title,
            done: false,
            daily: false,
            day: Some(format!("{fy:04}-{fm:02}-{fd:02}")),
            time,
        });
    }
    items
}

pub fn format_bytes(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut u = 0;
    while val >= 1024.0 && u + 1 < units.len() {
        val /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} B")
    } else {
        format!("{val:.1} {}", units[u])
    }
}

pub fn now_unix_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Only treat a `.crdownload` or `.part` file as an active browser download if it was
/// modified recently (<= 45s) OR its byte size actually grew since the previous poll.
/// This prevents old/abandoned partial files in `Downloads` from hijacking the idle clock.
pub fn is_active_download_file(
    name: &str,
    bytes: u64,
    prev_bytes: Option<u64>,
    modified_age_secs: Option<u64>,
) -> bool {
    let lower = name.to_ascii_lowercase();
    if !(lower.ends_with(".crdownload") || lower.ends_with(".part")) {
        return false;
    }
    let growing = prev_bytes.is_some_and(|prev| bytes > prev);
    if growing {
        return true;
    }
    modified_age_secs.is_some_and(|age| age <= 45)
}

pub fn format_idle_clock_label(lt: LocalTime, show_date: bool, en: bool) -> String {
    if !show_date {
        return lt.hhmm();
    }
    // 1970-01-01 was Thursday (index 4 where 0 = Sunday)
    let days = days_from_civil(lt.year, lt.month, lt.day);
    let dow = (days + 4).rem_euclid(7) as usize;
    let day_name = if en {
        ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][dow]
    } else {
        ["Min", "Sen", "Sel", "Rab", "Kam", "Jum", "Sab"][dow]
    };
    format!("{day_name} {} · {}", lt.day, lt.hhmm())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LyricSyncPref {
    pub offset: f64,
    #[serde(default)]
    pub candidate_idx: usize,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LyricSyncStore {
    #[serde(default)]
    pub entries: std::collections::HashMap<String, LyricSyncPref>,
}

impl LyricSyncStore {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("lyric-sync.json");
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("lyric-sync.{}.tmp", uuid::Uuid::new_v4().simple()));
        let data = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(&tmp, data)?;
        let target = dir.join("lyric-sync.json");
        let mut last_err = None;
        for _ in 0..4 {
            match std::fs::rename(&tmp, &target) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    last_err = Some(e);
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
            }
        }
        let _ = std::fs::remove_file(&tmp);
        Err(last_err.unwrap_or_else(|| std::io::Error::other("rename failed")))
    }

    pub fn normalize_key(title: &str, artist: &str) -> String {
        format!(
            "{}::{}",
            title.trim().to_ascii_lowercase(),
            artist.trim().to_ascii_lowercase()
        )
    }

    pub fn get(&self, title: &str, artist: &str) -> Option<LyricSyncPref> {
        let key = Self::normalize_key(title, artist);
        self.entries.get(&key).cloned()
    }

    pub fn set(&mut self, title: &str, artist: &str, offset: f64, candidate_idx: usize) {
        let offset = if offset.is_finite() {
            offset.clamp(-30.0, 30.0)
        } else {
            0.0
        };
        let key = Self::normalize_key(title, artist);
        if offset.abs() < 0.01 && candidate_idx == 0 {
            self.entries.remove(&key);
            return;
        }
        self.entries.insert(
            key,
            LyricSyncPref {
                offset: (offset * 10.0).round() / 10.0,
                candidate_idx,
                updated_at: now_unix_epoch(),
            },
        );
        if self.entries.len() > 200 {
            let mut by_age: Vec<(String, u64)> = self
                .entries
                .iter()
                .map(|(k, v)| (k.clone(), v.updated_at))
                .collect();
            by_age.sort_by_key(|(_, ts)| *ts);
            let drop_n = self.entries.len().saturating_sub(200);
            for (k, _) in by_age.into_iter().take(drop_n) {
                self.entries.remove(&k);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lrc_timestamps_sorted() {
        let lines = parse_lrc("[01:02.50]Second\n[00:10.00][00:20.00]<00:10.00>Repeat <00:10.50>word\n");
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "Repeat word");
        assert!((lines[0].seconds - 10.0).abs() < 0.01);
        assert_eq!(lines[2].text, "Second");
    }

    #[test]
    fn parses_ics_event_utc_shift() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:Kuliah\\, Pagi\r\nDTSTART:20261222T013000Z\r\nEND:VEVENT\r\nEND:VCALENDAR";
        let events = parse_ics(ics, 7);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].title, "Kuliah, Pagi");
        assert_eq!(events[0].day.as_deref(), Some("2026-12-22"));
        assert_eq!(events[0].time.as_deref(), Some("08:30"));
    }

    #[test]
    fn prayer_times_jakarta_reasonable() {
        let utc = LocalTime {
            year: 2026,
            month: 6,
            day: 15,
            hour: 5,
            minute: 0,
            second: 0,
            day_of_year: 166,
        };
        let sched = compute_prayer_schedule("jakarta", utc, false);
        assert_eq!(sched.city_label, "Jakarta");
        assert!((240..=305).contains(&sched.slots[0].1));
        assert!((1045..=1105).contains(&sched.slots[4].1));
    }

    #[test]
    fn issue1_ignores_stale_orphan_crdownload_and_accepts_active() {
        // Stale .crdownload from 2 hours ago (7200s) and not growing -> MUST NOT hijack clock!
        assert!(!is_active_download_file("old_installer.exe.crdownload", 4096, Some(4096), Some(7200)));
        assert!(!is_active_download_file("abandoned.zip.part", 1024, None, Some(120)));
        assert!(!is_active_download_file("finished.pdf", 9999, None, Some(1)));

        // Actively modified recently (<= 45s) or growing bytes -> active download!
        assert!(is_active_download_file("fresh.zip.crdownload", 500_000, None, Some(3)));
        assert!(is_active_download_file("growing.mp4.part", 2_000_000, Some(1_500_000), Some(60)));
    }

    #[test]
    fn idle_clock_date_formatting_id_and_en() {
        let lt = LocalTime {
            year: 2026,
            month: 12,
            day: 27,
            hour: 11,
            minute: 45,
            second: 0,
            day_of_year: 361,
        };
        assert_eq!(format_idle_clock_label(lt, false, false), "11:45");
        assert_eq!(format_idle_clock_label(lt, true, false), "Min 27 · 11:45");
        assert_eq!(format_idle_clock_label(lt, true, true), "Sun 27 · 11:45");
    }

    #[test]
    fn glass_theme_normalization_and_cycle() {
        assert_eq!(next_glass_theme("obsidian"), "ambient");
        assert_eq!(next_glass_theme("ambient"), "midnight");
        assert_eq!(next_glass_theme("midnight"), "aurora");
        assert_eq!(next_glass_theme("aurora"), "obsidian");
        assert_eq!(normalize_glass_theme("unknown"), "obsidian");
        assert_eq!(normalize_glass_theme("lunar"), "midnight");
        assert_eq!(normalize_glass_theme("prism"), "aurora");
        assert_eq!(normalize_glass_theme("adaptive"), "ambient");
    }

    #[test]
    fn lyric_sync_store_persists_per_track_offset_and_candidate() {
        let dir = std::env::temp_dir().join(format!("luna_sync_test_{}", uuid::Uuid::new_v4().simple()));
        let mut store = LyricSyncStore::default();
        store.set("Nights", "Frank Ocean", -1.4, 2);
        store.save(&dir).expect("save lyric-sync.json");

        let reloaded = LyricSyncStore::load(&dir);
        let pref = reloaded.get("nights ", " FRANK OCEAN").expect("case-insensitive lookup");
        assert!((pref.offset - (-1.4)).abs() < 0.01);
        assert_eq!(pref.candidate_idx, 2);

        // Resetting back to default cleans entry
        let mut s2 = reloaded;
        s2.set("Nights", "Frank Ocean", 0.0, 0);
        assert!(s2.get("Nights", "Frank Ocean").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_netease_yrc_word_by_word_and_tracks_held_notes() {
        let yrc = concat!(
            "{\"t\":0,\"c\":[{\"tx\":\"作词 : Jamie Miller\"}]}\n",
            "[12000,4500](12000,400,0)I (12400,600,0)remem(13000,500,0)ber (13500,1500,0)the (15000,1500,0)day\n",
            "[18000,3000](18000,1000,0)You (19000,1000,0)left (20000,1000,0)(oh)\n"
        );
        let lines = parse_lrc(yrc);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "I remember the day");
        assert_eq!(lines[1].text, "You left (oh)");
        assert!((lines[0].seconds - 12.0).abs() < 0.001);
        assert_eq!(lines[0].words.len(), 5);

        // Before line starts -> 0.0
        assert_eq!(lines[0].karaoke_progress(11.9, 18.0), 0.0);
        // Right after "I " (2 chars out of 18 chars) at 12.4s
        let p_after_i = lines[0].karaoke_progress(12.4, 18.0);
        assert!((p_after_i - (2.0 / 18.0)).abs() < 0.02, "got {p_after_i}");
        // Midpoint of held word "day" (starts at 15.0, dur 1.5s -> 15.75s = 50% of "day")
        let p_mid_day = lines[0].karaoke_progress(15.75, 18.0);
        let expected_mid_day = (15.0 + 1.5) / 18.0;
        assert!((p_mid_day - expected_mid_day).abs() < 0.03, "got {p_mid_day} vs {expected_mid_day}");
        // After last word finishes (16.5s) -> 1.0 even though next line isn't until 18.0s
        assert_eq!(lines[0].karaoke_progress(16.6, 18.0), 1.0);
    }
}
