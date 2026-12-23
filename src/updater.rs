use serde::{Deserialize, Serialize};
use std::path::Path;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_UPDATE_REPO: &str = "fibzzyy/luna-land";

#[derive(Clone, Debug, Serialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub asset_url: Option<String>,
    pub asset_name: Option<String>,
    pub asset_size: u64,
    pub notes: String,
    pub repo: String,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

pub fn parse_semver(tag: &str) -> Option<(u64, u64, u64)> {
    let trimmed = tag.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

pub fn is_trusted_github_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("").to_ascii_lowercase();
    host == "github.com"
        || host == "api.github.com"
        || host.ends_with(".githubusercontent.com")
}

pub fn sanitize_repo(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('/');
    let mut parts = trimmed.split('/');
    if let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) {
        let valid = |s: &str| {
            !s.is_empty()
                && s.len() <= 100
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        };
        if valid(owner) && valid(name) {
            return format!("{owner}/{name}");
        }
    }
    DEFAULT_UPDATE_REPO.to_string()
}

pub fn check_latest_release(repo_raw: &str) -> Result<UpdateCheckResult, String> {
    let repo = sanitize_repo(repo_raw);
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let body = https_get_bytes(&url, 10_000, None)?;
    let release: GhRelease =
        serde_json::from_slice(&body).map_err(|e| format!("Invalid GitHub response: {e}"))?;

    let latest = release.tag_name.trim_start_matches(['v', 'V']).to_string();
    let update_available = is_newer(APP_VERSION, &latest);

    let preferred_asset = release
        .assets
        .iter()
        .find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".exe") && !n.contains("setup") && (n.contains("luna") || n.contains("island"))
        })
        .or_else(|| {
            release
                .assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        });

    let notes = release
        .body
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(4)
        .collect::<Vec<_>>()
        .join(" · ");

    Ok(UpdateCheckResult {
        current_version: APP_VERSION.to_string(),
        latest_version: latest,
        update_available,
        release_url: release.html_url,
        asset_url: preferred_asset.map(|a| a.browser_download_url.clone()),
        asset_name: preferred_asset.map(|a| a.name.clone()),
        asset_size: preferred_asset.map(|a| a.size).unwrap_or(0),
        notes,
        repo,
    })
}

#[allow(dead_code)]
pub fn fetch_open_meteo(lat: f64, lon: f64) -> Result<(f64, f64), String> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,precipitation"
    );
    let bytes = https_get_bytes(&url, 8_000, None)?;
    let val: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let cur = val.get("current").ok_or("Missing weather payload")?;
    let temp = cur
        .get("temperature_2m")
        .and_then(|v| v.as_f64())
        .ok_or("Missing temperature")?;
    let precip = cur
        .get("precipitation")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    Ok((temp, precip))
}

fn clean_track_query(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if let Some(stripped) = s.strip_suffix(" - Topic") {
        s = stripped.trim().to_string();
    }
    for (open, close) in [('(', ')'), ('[', ']'), ('【', '】')] {
        while let Some(a) = s.find(open) {
            if let Some(rel_b) = s[a..].find(close) {
                let inner = s[a + open.len_utf8()..a + rel_b].to_ascii_lowercase();
                if inner.contains("official")
                    || inner.contains("video")
                    || inner.contains("lyric")
                    || inner.contains("audio")
                    || inner.contains("mv")
                    || inner.contains("hd")
                    || inner.contains("4k")
                    || inner.contains("remaster")
                    || inner.contains("lirik")
                    || inner.contains("visualizer")
                {
                    s.replace_range(a..a + rel_b + close.len_utf8(), " ");
                } else {
                    break;
                }
            } else {
                break;
            }
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn fetch_lrclib_exact(track: &str, artist: &str, duration_sec: f64) -> Option<String> {
    use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
    if track.is_empty() || artist.is_empty() {
        return None;
    }
    let t_enc = utf8_percent_encode(track, NON_ALPHANUMERIC);
    let a_enc = utf8_percent_encode(artist, NON_ALPHANUMERIC);
    let mut url = format!("https://lrclib.net/api/get?track_name={t_enc}&artist_name={a_enc}");
    if (15.0..=1800.0).contains(&duration_sec) {
        url.push_str(&format!("&duration={}", duration_sec.round() as u64));
    }
    let bytes = https_get_bytes(&url, 6_000, None).ok()?;
    let val = serde_json::from_slice::<serde_json::Value>(&bytes).ok()?;
    let synced = val.get("syncedLyrics")?.as_str()?;
    if !synced.trim().is_empty() {
        Some(synced.to_string())
    } else {
        None
    }
}

pub fn fetch_auto_lyrics(title: &str, artist: &str, duration_sec: f64) -> Option<String> {
    use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
    let clean_title = clean_track_query(title);
    let clean_artist = clean_track_query(artist);
    if clean_title.is_empty() {
        return None;
    }

    if !clean_artist.is_empty() {
        if let Some(synced) = fetch_lrclib_exact(&clean_title, &clean_artist, duration_sec) {
            return Some(synced);
        }
    }

    if let Some((lhs, rhs)) = clean_title.split_once(" - ") {
        let lhs = lhs.trim();
        let rhs = rhs.trim();
        if let Some(synced) = fetch_lrclib_exact(rhs, lhs, duration_sec) {
            return Some(synced);
        }
        if let Some(synced) = fetch_lrclib_exact(lhs, rhs, duration_sec) {
            return Some(synced);
        }
    }

    let query = if clean_artist.is_empty()
        || clean_title.to_ascii_lowercase().contains(&clean_artist.to_ascii_lowercase())
    {
        clean_title.clone()
    } else {
        format!("{clean_title} {clean_artist}")
    };
    let q_enc = utf8_percent_encode(&query, NON_ALPHANUMERIC);
    let url = format!("https://lrclib.net/api/search?q={q_enc}");
    let bytes = https_get_bytes(&url, 6_000, None).ok()?;
    let arr = serde_json::from_slice::<serde_json::Value>(&bytes).ok()?;
    let list = arr.as_array()?;

    let has_dur = (15.0..=1800.0).contains(&duration_sec);
    let mut best: Option<(f64, String)> = None;
    for (idx, item) in list.iter().take(15).enumerate() {
        let Some(synced) = item.get("syncedLyrics").and_then(|v| v.as_str()) else {
            continue;
        };
        if synced.trim().is_empty() {
            continue;
        }
        let item_dur = item.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let dur_diff = if has_dur && item_dur >= 15.0 {
            (item_dur - duration_sec).abs()
        } else {
            25.0 + idx as f64
        };
        let score = dur_diff + (idx as f64) * 0.25;
        if best.as_ref().is_none_or(|(bs, _)| score < *bs) {
            best = Some((score, synced.to_string()));
        }
    }
    best.map(|(_, s)| s)
}

pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = exe.with_extension("exe.old");
        if old.exists() {
            let _ = std::fs::remove_file(old);
        }
    }
}

pub fn download_and_install_update<F: Fn(u8)>(
    asset_url: &str,
    asset_name: &str,
    data_dir: &Path,
    on_progress: F,
) -> Result<String, String> {
    if !is_trusted_github_url(asset_url) {
        return Err("Untrusted update host. Only GitHub Releases HTTPS URLs are allowed.".into());
    }
    let updates_dir = data_dir.join("updates");
    std::fs::create_dir_all(&updates_dir).map_err(|e| e.to_string())?;

    let safe_name: String = asset_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    let target_file = updates_dir.join(if safe_name.is_empty() {
        "Luna-Land-update.exe".to_string()
    } else {
        safe_name.clone()
    });

    let bytes = https_get_bytes(asset_url, 120_000, Some(&on_progress))?;
    if bytes.len() < 64 * 1024 || &bytes[..2] != b"MZ" {
        return Err("Downloaded file is not a valid Windows executable.".into());
    }
    std::fs::write(&target_file, &bytes).map_err(|e| format!("Failed saving update: {e}"))?;

    let is_installer = safe_name.to_ascii_lowercase().contains("setup");
    if is_installer {
        std::process::Command::new(&target_file)
            .spawn()
            .map_err(|e| format!("Failed launching installer: {e}"))?;
        return Ok("Installer launched".into());
    }

    let current = std::env::current_exe().map_err(|e| e.to_string())?;
    let backup = current.with_extension("exe.old");
    let _ = std::fs::remove_file(&backup);
    std::fs::rename(&current, &backup).map_err(|e| format!("Cannot stage current binary: {e}"))?;

    if let Err(err) = std::fs::copy(&target_file, &current) {
        let _ = std::fs::rename(&backup, &current);
        return Err(format!("Cannot install new binary: {err}"));
    }
    let _ = std::fs::remove_file(&target_file);

    std::process::Command::new(&current)
        .spawn()
        .map_err(|e| format!("Failed restarting Luna Land: {e}"))?;
    Ok("Updated and relaunching".into())
}

#[cfg(windows)]
fn https_get_bytes(
    url: &str,
    timeout_ms: u32,
    on_progress: Option<&dyn Fn(u8)>,
) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_CONTENT_LENGTH,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
        WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders,
        WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    };

    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "Only HTTPS URLs are permitted".to_string())?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().unwrap_or(443)),
        None => (host_port, 443u16),
    };

    let ua: Vec<u16> = format!("Luna-Land/{APP_VERSION}\0")
        .encode_utf16()
        .collect();
    let host_w: Vec<u16> = host.encode_utf16().chain([0]).collect();
    let path_w: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let verb_w: Vec<u16> = "GET\0".encode_utf16().collect();
    let headers_w: Vec<u16> = "Accept: application/vnd.github+json, */*\r\n\0"
        .encode_utf16()
        .collect();

    unsafe {
        let session = WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHTTP initialization failed".into());
        }
        let _ = WinHttpSetTimeouts(
            session,
            timeout_ms as i32,
            timeout_ms as i32,
            timeout_ms as i32,
            timeout_ms as i32,
        );

        let connect = WinHttpConnect(session, host_w.as_ptr(), port, 0);
        if connect.is_null() {
            WinHttpCloseHandle(session);
            return Err(format!("Cannot connect to {host}"));
        }

        let request = WinHttpOpenRequest(
            connect,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err("Failed creating HTTPS request".into());
        }

        let sent = WinHttpSendRequest(
            request,
            headers_w.as_ptr(),
            (headers_w.len() - 1) as u32,
            std::ptr::null_mut(),
            0,
            0,
            0,
        );
        if sent == 0 || WinHttpReceiveResponse(request, std::ptr::null_mut()) == 0 {
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err("Network request failed or timed out".into());
        }

        let mut status_code: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut status_code as *mut _ as *mut _,
            &mut status_len,
            std::ptr::null_mut(),
        );
        if !(200..300).contains(&status_code) {
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err(if status_code == 404 {
                "No published GitHub Release found yet".into()
            } else {
                format!("HTTP {status_code}")
            });
        }

        let mut content_len: u32 = 0;
        let mut cl_size = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut content_len as *mut _ as *mut _,
            &mut cl_size,
            std::ptr::null_mut(),
        );

        let mut out = Vec::with_capacity((content_len as usize).min(32 * 1024 * 1024));
        const MAX_DOWNLOAD: usize = 64 * 1024 * 1024;
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(request, &mut avail) == 0 || avail == 0 {
                break;
            }
            if out.len().saturating_add(avail as usize) > MAX_DOWNLOAD {
                WinHttpCloseHandle(request);
                WinHttpCloseHandle(connect);
                WinHttpCloseHandle(session);
                return Err("Download exceeds 64 MB limit".into());
            }
            let chunk_size = (avail as usize).min(65536);
            let old_len = out.len();
            out.resize(old_len + chunk_size, 0);
            let mut read: u32 = 0;
            if WinHttpReadData(
                request,
                out[old_len..].as_mut_ptr() as *mut _,
                chunk_size as u32,
                &mut read,
            ) == 0
            {
                break;
            }
            out.truncate(old_len + read as usize);
            if read == 0 {
                break;
            }
            if let Some(cb) = on_progress {
                if content_len > 0 {
                    let pct = ((out.len() as u64 * 100) / (content_len as u64)).min(100) as u8;
                    cb(pct);
                }
            }
        }

        WinHttpCloseHandle(request);
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);
        Ok(out)
    }
}

#[cfg(not(windows))]
fn https_get_bytes(
    _url: &str,
    _timeout_ms: u32,
    _on_progress: Option<&dyn Fn(u8)>,
) -> Result<Vec<u8>, String> {
    Err("WinHTTP only available on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer("0.2.0", "0.2.1"));
        assert!(is_newer("0.2.0", "v0.3.0"));
        assert!(is_newer("0.2.0", "1.0.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
    }

    #[test]
    fn trusted_github_hosts_validated() {
        assert!(is_trusted_github_url("https://github.com/fibzzyy/luna-land/releases/download/v0.3.0/Luna-Land-x64.exe"));
        assert!(is_trusted_github_url("https://objects.githubusercontent.com/some/asset"));
        assert!(!is_trusted_github_url("http://github.com/fibzzyy/x"));
        assert!(!is_trusted_github_url("https://evil.example.com/github.com/x.exe"));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires internet access to lrclib.net"]
    fn live_lrclib_auto_lyrics_fetches_synced_lrc() {
        let lrc = fetch_auto_lyrics("Nights", "Frank Ocean", 307.0)
            .expect("LRCLIB should return synced lyrics for Nights - Frank Ocean");
        let parsed = crate::state::parse_lrc(&lrc);
        assert!(parsed.len() >= 10, "expected >= 10 synced lines, got {}", parsed.len());
    }
}
