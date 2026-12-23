use std::path::PathBuf;

use axum::{Json, extract::Path, http::StatusCode, response::IntoResponse};

use crate::win_audio;
use crate::win_media;
use crate::win_system;

use super::HttpError;

const UNAVAILABLE: HttpError = (StatusCode::SERVICE_UNAVAILABLE, "Windows control unavailable.");

#[cfg(not(windows))]
pub fn launch(url: &str) -> Result<(), Box<dyn std::error::Error>> {
    std::process::Command::new("xdg-open").arg(url).spawn()?;
    Ok(())
}

pub async fn action(Path(action): Path<String>) -> Result<StatusCode, HttpError> {
    let ok = match action.as_str() {
        "wifi" => win_system::shell_open("ms-settings:network-wifi"),
        "bluetooth" => win_system::shell_open("ms-settings:bluetooth"),
        "display" => win_system::shell_open("ms-settings:display"),
        "sound" => win_system::shell_open("ms-settings:sound"),
        "privacy" => win_system::shell_open("ms-settings:privacy-microphone"),
        "notifications" => win_system::shell_open("ms-settings:notifications"),
        "explorer" => win_system::shell_open("explorer.exe"),
        "calculator" => win_system::shell_open("calc.exe"),
        "notepad" => win_system::shell_open("notepad.exe"),
        "calendar" => win_system::shell_open("ms-settings:dateandtime"),
        "camera" => win_system::shell_open("ms-settings:privacy-webcam"),
        "play" => {
            win_system::send_vk(0xb3);
            true
        }
        "next" => {
            win_system::send_vk(0xb0);
            true
        }
        "previous" => {
            win_system::send_vk(0xb1);
            true
        }
        "mute" => {
            win_system::send_vk(0xad);
            true
        }
        "quieter" => {
            win_system::send_vk(0xae);
            true
        }
        "louder" => {
            win_system::send_vk(0xaf);
            true
        }
        "mic-off" | "mic-on" => {
            let mute = action == "mic-off";
            tokio::task::spawn_blocking(move || win_audio::set_mic_mute(mute))
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or(false)
        }
        "quit" => {
            tokio::spawn(async {
                tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                std::process::exit(0);
            });
            true
        }
        _ => return Err((StatusCode::NOT_FOUND, "Action not found.")),
    };
    if ok {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(UNAVAILABLE)
    }
}

pub async fn devices() -> impl IntoResponse {
    let (battery, charging) = win_system::battery_status();
    let mic_muted = tokio::task::spawn_blocking(win_audio::is_mic_muted)
        .await
        .ok()
        .flatten();
    Json(serde_json::json!({
        "battery": battery,
        "charging": charging,
        "micMuted": mic_muted
    }))
}

pub async fn media() -> Json<serde_json::Value> {
    let snap = tokio::task::spawn_blocking(|| win_media::query_media(true))
        .await
        .unwrap_or_default();
    Json(serde_json::to_value(snap).unwrap_or_else(|_| serde_json::json!({"available": false})))
}

pub async fn downloads() -> Json<serde_json::Value> {
    let mut entries = Vec::new();
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        if let Ok(mut directory) = tokio::fs::read_dir(PathBuf::from(profile).join("Downloads")).await {
            while let Ok(Some(item)) = directory.next_entry().await {
                let name = item.file_name().to_string_lossy().into_owned();
                if name.ends_with(".crdownload") || name.ends_with(".part") {
                    if let Ok(metadata) = item.metadata().await {
                        if metadata.is_file() {
                            entries.push(serde_json::json!({"name": name, "bytes": metadata.len()}));
                        }
                    }
                }
                if entries.len() >= 20 {
                    break;
                }
            }
        }
    }
    Json(serde_json::json!({"items": entries}))
}
