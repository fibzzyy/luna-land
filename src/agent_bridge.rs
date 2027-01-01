use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::shared::{Entry, Note};
use crate::state::{TodoItem, UiConfig, now_unix_epoch};
use crate::updater::APP_VERSION;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum AgentCommand {
    DropFile {
        path: String,
        #[serde(default)]
        message: Option<String>,
        #[serde(default)]
        open_transfer: bool,
    },
    SendNote {
        text: String,
        #[serde(default)]
        title: Option<String>,
    },
    SetActivity {
        title: String,
        #[serde(default)]
        detail: Option<String>,
        #[serde(default)]
        progress: Option<u8>,
    },
    ClearActivity {
        #[serde(default)]
        message: Option<String>,
    },
    Toast {
        title: String,
        body: String,
    },
    Notify {
        title: String,
        body: String,
        #[serde(default)]
        open_tab: Option<String>,
    },
    Timer {
        action: String,
        #[serde(default)]
        minutes: Option<u16>,
        #[serde(default)]
        message: Option<String>,
    },
    Media {
        action: String,
        #[serde(default)]
        volume: Option<u8>,
    },
    ReloadConfig,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AgentStatusActivity {
    pub title: String,
    pub detail: Option<String>,
    pub progress: Option<u8>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AgentStatusTimer {
    pub running: bool,
    pub is_break: bool,
    pub remaining_sec: i32,
    pub focus_minutes: i32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AgentStatusMedia {
    pub available: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app: String,
    pub playing: bool,
    pub position_sec: f64,
    pub duration_sec: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AgentStatusSnapshot {
    pub version: String,
    pub updated_at_epoch: u64,
    pub paired: bool,
    pub direct_ap_active: bool,
    pub expanded: bool,
    pub active_activity: Option<AgentStatusActivity>,
    pub timer: AgentStatusTimer,
    pub media: AgentStatusMedia,
    pub volume_pct: Option<u8>,
    pub muted: Option<bool>,
    pub mic_muted: Option<bool>,
    pub todo_total: usize,
    pub todo_done: usize,
    pub transfer_files_count: usize,
    pub notes_count: usize,
    #[serde(default)]
    pub glass_theme: String,
}

fn queue_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("agent-queue")
}

fn status_path(data_dir: &Path) -> PathBuf {
    data_dir.join("agent-status.json")
}

pub fn write_status_snapshot(data_dir: &Path, snap: &AgentStatusSnapshot) -> Result<(), String> {
    std::fs::create_dir_all(data_dir).map_err(|e| format!("Failed creating data dir: {e}"))?;
    let tmp = data_dir.join(format!("agent-status.{}.next", uuid::Uuid::new_v4().simple()));
    let final_path = status_path(data_dir);
    let payload = serde_json::to_vec(snap).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, payload).map_err(|e| e.to_string())?;
    let mut last_err = None;
    for _ in 0..3 {
        match std::fs::rename(&tmp, &final_path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(12));
            }
        }
    }
    let _ = std::fs::remove_file(&tmp);
    Err(last_err.map(|e| e.to_string()).unwrap_or_else(|| "rename failed".into()))
}

pub fn read_status_snapshot(data_dir: &Path) -> Option<AgentStatusSnapshot> {
    let raw = std::fs::read(status_path(data_dir)).ok()?;
    serde_json::from_slice(&raw).ok()
}

static QUEUE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn enqueue_command(data_dir: &Path, cmd: &AgentCommand) -> Result<(), String> {
    let dir = queue_dir(data_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed creating agent queue: {e}"))?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = QUEUE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let stem = format!("{ts:016}-{seq:08}-{}", Uuid::new_v4().simple());
    let tmp = dir.join(format!("{stem}.next"));
    let final_path = dir.join(format!("{stem}.json"));
    let payload = serde_json::to_vec(cmd).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, payload).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &final_path).map_err(|e| e.to_string())?;
    crate::island_win::notify_agent_ipc();
    Ok(())
}

pub fn drain_queue(data_dir: &Path) -> Vec<AgentCommand> {
    let dir = queue_dir(data_dir);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    paths.sort();

    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        match std::fs::read(&p) {
            Ok(raw) => {
                if let Ok(cmd) = serde_json::from_slice::<AgentCommand>(&raw) {
                    out.push(cmd);
                }
                let _ = std::fs::remove_file(&p);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e)
                if e.raw_os_error() == Some(32)
                    || e.kind() == std::io::ErrorKind::PermissionDenied =>
            {
                // Transient Windows sharing violation: keep file for next drain tick
            }
            Err(_) => {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
    out
}

pub fn mcp_config_snippet() -> String {
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| r"C:\Users\<USER>\AppData\Local\Programs\Luna Land\Luna Land.exe".into());
    serde_json::to_string_pretty(&json!({
        "mcpServers": {
            "luna-land": {
                "command": exe,
                "args": ["--mcp"]
            }
        }
    }))
    .unwrap_or_default()
}

fn load_library_files(data_dir: &Path) -> Vec<Entry> {
    std::fs::read(data_dir.join("library.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn load_library_notes(data_dir: &Path) -> Vec<Note> {
    std::fs::read(data_dir.join("notes.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn format_todo_list(todos: &[TodoItem]) -> Value {
    let items: Vec<Value> = todos
        .iter()
        .enumerate()
        .map(|(i, t)| {
            json!({
                "index": i + 1,
                "title": t.title,
                "done": t.done,
                "daily": t.daily,
                "day": t.day,
                "time": t.time,
            })
        })
        .collect();
    json!({
        "total": todos.len(),
        "done": todos.iter().filter(|t| t.done).count(),
        "items": items,
    })
}

fn parse_bounded_u64(args: &Value, key: &str, min: u64, max: u64) -> Result<Option<u64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let Some(n) = v.as_u64() else {
                return Err(format!("{key} must be an integer between {min} and {max}"));
            };
            if n < min || n > max {
                return Err(format!("{key} must be between {min} and {max} (got {n})"));
            }
            Ok(Some(n))
        }
    }
}

fn clamp_chars(raw: &str, max_chars: usize) -> String {
    raw.chars().take(max_chars).collect()
}

pub fn handle_todo_action(data_dir: &Path, args: &Value) -> Result<String, String> {
    let action = args
        .get("action")
        .and_then(|v| v.as_str())
        .unwrap_or("list")
        .trim()
        .to_ascii_lowercase();
    let mut cfg = UiConfig::load(data_dir);
    let mut changed = false;

    let summary = match action.as_str() {
        "list" => "Listed Luna Land todos.".to_string(),
        "add" => {
            let title = clamp_chars(
                args.get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim(),
                200,
            );
            if title.is_empty() {
                return Err("title is required for action='add'".into());
            }
            if cfg.todos.len() >= 100 {
                return Err("Todo list reached maximum limit (100 items).".into());
            }
            let daily = args.get("daily").and_then(|v| v.as_bool()).unwrap_or(false);
            let time = args
                .get("time")
                .and_then(|v| v.as_str())
                .map(|s| clamp_chars(s.trim(), 16))
                .filter(|s| !s.is_empty());
            cfg.todos.push(TodoItem {
                title: title.clone(),
                done: false,
                daily,
                day: None,
                time,
            });
            changed = true;
            format!("Added todo #{}: {title}", cfg.todos.len())
        }
        "done" | "undone" => {
            let idx_1 = args
                .get("index")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| "1-based index is required".to_string())? as usize;
            if idx_1 == 0 || idx_1 > cfg.todos.len() {
                return Err(format!("Todo index {idx_1} out of range (1..={})", cfg.todos.len()));
            }
            let done = action == "done";
            cfg.todos[idx_1 - 1].done = done;
            changed = true;
            let state_word = if done { "done" } else { "pending" };
            format!("Marked todo #{idx_1} ('{}') as {state_word}.", cfg.todos[idx_1 - 1].title)
        }
        "remove" | "delete" => {
            let idx_1 = args
                .get("index")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| "1-based index is required".to_string())? as usize;
            if idx_1 == 0 || idx_1 > cfg.todos.len() {
                return Err(format!("Todo index {idx_1} out of range (1..={})", cfg.todos.len()));
            }
            let removed = cfg.todos.remove(idx_1 - 1);
            changed = true;
            format!("Removed todo #{idx_1}: {}", removed.title)
        }
        "clear_done" => {
            let before = cfg.todos.len();
            cfg.todos.retain(|t| !t.done);
            let removed = before - cfg.todos.len();
            if removed > 0 {
                changed = true;
            }
            format!("Cleared {removed} completed todo item(s).")
        }
        _ => return Err(format!("Unknown todo action: {action}. Use list, add, done, undone, remove, or clear_done.")),
    };

    if changed {
        cfg.save(data_dir).map_err(|e| format!("Failed saving todos: {e}"))?;
        enqueue_command(data_dir, &AgentCommand::ReloadConfig)?;
    }

    let payload = json!({
        "ok": true,
        "message": summary,
        "todos": format_todo_list(&cfg.todos),
    });
    Ok(serde_json::to_string_pretty(&payload).unwrap_or(summary))
}

fn handle_list_transfer(data_dir: &Path, args: &Value) -> Result<String, String> {
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(15)
        .clamp(1, 100) as usize;
    let incoming_only = args
        .get("incoming_only")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let files = load_library_files(data_dir);
    let notes = load_library_notes(data_dir);
    let snap = read_status_snapshot(data_dir);

    let file_items: Vec<Value> = files
        .iter()
        .rev()
        .filter(|e| !incoming_only || e.incoming)
        .take(limit)
        .map(|e| {
            let raw_path = data_dir.join("files").join(e.id.to_string());
            let path_str = if raw_path.is_file() {
                raw_path.to_string_lossy().into_owned()
            } else {
                String::new()
            };
            json!({
                "id": e.id.to_string(),
                "name": e.name,
                "bytes": e.bytes,
                "sizeKB": (e.bytes as f64 / 1024.0 * 10.0).round() / 10.0,
                "incomingFromPhone": e.incoming,
                "shared": e.shared_with.is_some(),
                "localPath": path_str,
            })
        })
        .collect();

    let note_items: Vec<Value> = notes
        .iter()
        .rev()
        .filter(|n| !incoming_only || n.incoming)
        .take(limit)
        .map(|n| {
            json!({
                "id": n.id.to_string(),
                "incomingFromPhone": n.incoming,
                "text": n.text,
            })
        })
        .collect();

    let payload = json!({
        "paired": snap.as_ref().map(|s| s.paired).unwrap_or(false),
        "directApActive": snap.as_ref().map(|s| s.direct_ap_active).unwrap_or(false),
        "totalFiles": files.len(),
        "totalNotes": notes.len(),
        "files": file_items,
        "notes": note_items,
    });
    Ok(serde_json::to_string_pretty(&payload).unwrap_or_default())
}

fn handle_get_status(data_dir: &Path, args: &Value) -> Result<String, String> {
    let include_todos = args
        .get("include_todos")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let cfg = UiConfig::load(data_dir);
    let files = load_library_files(data_dir);
    let notes = load_library_notes(data_dir);
    let snap = read_status_snapshot(data_dir);
    let now = now_unix_epoch();
    let age_sec = snap.as_ref().map(|s| now.saturating_sub(s.updated_at_epoch));

    let mut payload = match snap {
        Some(s) => json!({
            "version": s.version,
            "mcpVersion": APP_VERSION,
            "statusAgeSec": age_sec,
            "paired": s.paired,
            "directApActive": s.direct_ap_active,
            "expanded": s.expanded,
            "activeActivity": s.active_activity,
            "timer": s.timer,
            "media": s.media,
            "volumePct": s.volume_pct,
            "muted": s.muted,
            "micMuted": s.mic_muted,
            "todoCount": cfg.todos.len(),
            "todoDone": cfg.todos.iter().filter(|t| t.done).count(),
            "transferFilesCount": files.len(),
            "notesCount": notes.len(),
            "language": cfg.language,
            "monitorMode": cfg.monitor_mode,
            "glassTheme": cfg.glass_theme,
        }),
        None => json!({
            "version": APP_VERSION,
            "mcpVersion": APP_VERSION,
            "statusAgeSec": Value::Null,
            "note": "Luna Land desktop instance has not written a live snapshot yet.",
            "todoCount": cfg.todos.len(),
            "todoDone": cfg.todos.iter().filter(|t| t.done).count(),
            "transferFilesCount": files.len(),
            "notesCount": notes.len(),
            "language": cfg.language,
            "monitorMode": cfg.monitor_mode,
            "glassTheme": cfg.glass_theme,
        }),
    };

    if include_todos {
        payload["todos"] = format_todo_list(&cfg.todos);
    }
    Ok(serde_json::to_string_pretty(&payload).unwrap_or_default())
}

fn normalize_tab_name(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "music" | "musik" | "lyrics" | "lirik" => Some("music"),
        "notifications" | "notif" | "notifikasi" => Some("notifications"),
        "transfer" | "phone" | "hp" => Some("transfer"),
        "focus" | "timer" | "pomodoro" => Some("focus"),
        "capture" | "snip" | "screenshot" => Some("capture"),
        "controls" | "audio" | "system" => Some("controls"),
        "settings" | "pengaturan" => Some("settings"),
        _ => None,
    }
}

pub fn handle_mcp_request(data_dir: &Path, req: &Value) -> Option<Value> {
    let id = req.get("id").cloned()?;
    let Some(method) = req.get("method").and_then(|m| m.as_str()) else {
        return Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32600, "message": "Invalid Request: missing method" }
        }));
    };

    match method {
        "initialize" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": "luna-land",
                    "version": APP_VERSION
                }
            }
        })),
        "ping" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        })),
        "tools/list" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "tools": [
                    {
                        "name": "lunare_drop_file",
                        "description": "Drop a local file (e.g. finished build, APK, ZIP, report) directly into Luna Land's Phone Transfer shelf so the user can download it to their phone immediately.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "path": {
                                    "type": "string",
                                    "description": "Absolute local path to the file to share."
                                },
                                "message": {
                                    "type": "string",
                                    "description": "Optional short status message shown in Dynamic Island toast."
                                },
                                "open_transfer": {
                                    "type": "boolean",
                                    "description": "If true, expands the Dynamic Island Transfer tab right away."
                                }
                            },
                            "required": ["path"]
                        }
                    },
                    {
                        "name": "lunare_send_note",
                        "description": "Send a short text note, URL, or snippet to Luna Land's Phone Transfer notes.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "text": {
                                    "type": "string",
                                    "description": "Text content or link to send to the phone transfer list."
                                },
                                "title": {
                                    "type": "string",
                                    "description": "Optional sender/title shown in toast."
                                }
                            },
                            "required": ["text"]
                        }
                    },
                    {
                        "name": "lunare_set_activity",
                        "description": "Display a live AI Agent task and optional percentage progress (0-100) on Luna Land.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "title": {
                                    "type": "string",
                                    "description": "Short task title (e.g. 'Building APK', 'Running Tests')."
                                },
                                "detail": {
                                    "type": "string",
                                    "description": "Optional sub-status detail."
                                },
                                "progress": {
                                    "type": "integer",
                                    "minimum": 0,
                                    "maximum": 100,
                                    "description": "Optional completion percentage 0..100."
                                }
                            },
                            "required": ["title"]
                        }
                    },
                    {
                        "name": "lunare_clear_activity",
                        "description": "Clear the active AI Agent progress pill on Luna Land and optionally show a completion toast.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "message": {
                                    "type": "string",
                                    "description": "Optional completion notification shown on Dynamic Island."
                                }
                            }
                        }
                    },
                    {
                        "name": "lunare_notify",
                        "description": "Send a toast notification to the Dynamic Island (recorded in the Notifications tab) and optionally expand a specific tab.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "title": {
                                    "type": "string",
                                    "description": "Short notification title (default: 'AI Agent')."
                                },
                                "body": {
                                    "type": "string",
                                    "description": "Notification message text."
                                },
                                "open_tab": {
                                    "type": "string",
                                    "enum": ["music", "notifications", "transfer", "focus", "capture", "controls", "settings"],
                                    "description": "Optional Dynamic Island tab to expand alongside the notification."
                                }
                            },
                            "required": ["body"]
                        }
                    },
                    {
                        "name": "lunare_timer",
                        "description": "Control Luna Land's built-in Pomodoro focus timer from an AI agent.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "action": {
                                    "type": "string",
                                    "enum": ["start", "pause", "reset", "set", "break"],
                                    "description": "Timer action to perform."
                                },
                                "minutes": {
                                    "type": "integer",
                                    "minimum": 1,
                                    "maximum": 180,
                                    "description": "Optional duration in minutes (used by 'set', 'start', or 'break')."
                                },
                                "message": {
                                    "type": "string",
                                    "description": "Optional toast message shown when timer changes."
                                }
                            },
                            "required": ["action"]
                        }
                    },
                    {
                        "name": "lunare_media",
                        "description": "Control active Windows media playback (SMTC), master volume/mute, or microphone mute via Luna Land.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "action": {
                                    "type": "string",
                                    "enum": ["play_pause", "next", "previous", "mute_toggle", "set_volume", "mic_mute", "mic_unmute"],
                                    "description": "Media or audio action to execute."
                                },
                                "volume": {
                                    "type": "integer",
                                    "minimum": 0,
                                    "maximum": 100,
                                    "description": "Target master volume 0..100 (required when action='set_volume')."
                                }
                            },
                            "required": ["action"]
                        }
                    },
                    {
                        "name": "lunare_todo",
                        "description": "Inspect and manage Luna Land's built-in Todo list (works even when the Island is closed and syncs live when open).",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "action": {
                                    "type": "string",
                                    "enum": ["list", "add", "done", "undone", "remove", "clear_done"],
                                    "description": "Operation to perform on the todo list."
                                },
                                "title": {
                                    "type": "string",
                                    "description": "Todo text (required when action='add')."
                                },
                                "index": {
                                    "type": "integer",
                                    "minimum": 1,
                                    "description": "1-based item index from 'list' (required for done/undone/remove)."
                                },
                                "daily": {
                                    "type": "boolean",
                                    "description": "Optional flag for recurring daily task on 'add'."
                                },
                                "time": {
                                    "type": "string",
                                    "description": "Optional HH:MM reminder tag on 'add'."
                                }
                            },
                            "required": ["action"]
                        }
                    },
                    {
                        "name": "lunare_list_transfer",
                        "description": "Read files and notes currently on Luna Land's Phone Transfer shelf, including incoming screenshots/files/notes sent from the user's phone with exact local paths.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "limit": {
                                    "type": "integer",
                                    "minimum": 1,
                                    "maximum": 100,
                                    "default": 15,
                                    "description": "Maximum number of recent files and notes to return."
                                },
                                "incoming_only": {
                                    "type": "boolean",
                                    "default": false,
                                    "description": "If true, returns only items sent from the phone to this PC."
                                }
                            }
                        }
                    },
                    {
                        "name": "lunare_get_status",
                        "description": "Get a live snapshot of Luna Land: current track/player, Pomodoro timer, volume/mic mute, active AI activity, pairing status, glass theme, and item counts.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "include_todos": {
                                    "type": "boolean",
                                    "default": false,
                                    "description": "If true, includes the full todo list in the response."
                                }
                            }
                        }
                    },
                    {
                        "name": "lunare_theme",
                        "description": "Switch Luna Land's animated gradient theme live (zero extra RAM, 144 Hz smooth).",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "theme": {
                                    "type": "string",
                                    "enum": ["obsidian", "ambient", "midnight", "aurora"],
                                    "description": "Theme preset to apply."
                                }
                            },
                            "required": ["theme"]
                        }
                    }
                ]
            }
        })),
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or(Value::Null);
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));

            let res: Result<String, String> = (|| match name {
                "lunare_drop_file" => {
                    let path_str = args.get("path").and_then(|v| v.as_str()).unwrap_or("").trim();
                    let p = Path::new(path_str);
                    if path_str.is_empty() || !p.is_file() {
                        Err(format!("File not found: {path_str}"))
                    } else {
                        let abs = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
                        let message = args.get("message").and_then(|v| v.as_str()).map(String::from);
                        let open_transfer = args.get("open_transfer").and_then(|v| v.as_bool()).unwrap_or(false);
                        let file_name = abs.file_name().and_then(|n| n.to_str()).unwrap_or(path_str).to_string();
                        enqueue_command(
                            data_dir,
                            &AgentCommand::DropFile {
                                path: abs.to_string_lossy().into_owned(),
                                message,
                                open_transfer,
                            },
                        )?;
                        Ok(format!("Dropped '{file_name}' into Luna Land Transfer shelf."))
                    }
                }
                "lunare_send_note" => {
                    let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                    if text.is_empty() {
                        Err("text must not be empty".into())
                    } else if text.len() > 65_536 {
                        Err("text exceeds 64 KB limit".into())
                    } else {
                        let title = args
                            .get("title")
                            .and_then(|v| v.as_str())
                            .map(|s| clamp_chars(s.trim(), 80))
                            .filter(|s| !s.is_empty());
                        enqueue_command(data_dir, &AgentCommand::SendNote { text, title })?;
                        Ok("Sent note to Luna Land Transfer.".into())
                    }
                }
                "lunare_set_activity" => {
                    let title = clamp_chars(
                        args.get("title").and_then(|v| v.as_str()).unwrap_or("").trim(),
                        120,
                    );
                    if title.is_empty() {
                        Err("title must not be empty".into())
                    } else {
                        let detail = args
                            .get("detail")
                            .and_then(|v| v.as_str())
                            .map(|s| clamp_chars(s.trim(), 240))
                            .filter(|s| !s.is_empty());
                        let progress = parse_bounded_u64(&args, "progress", 0, 100)?.map(|n| n as u8);
                        enqueue_command(
                            data_dir,
                            &AgentCommand::SetActivity {
                                title: title.clone(),
                                detail,
                                progress,
                            },
                        )?;
                        Ok(format!("Updated Dynamic Island live activity: {title}"))
                    }
                }
                "lunare_clear_activity" => {
                    let message = args
                        .get("message")
                        .and_then(|v| v.as_str())
                        .map(|s| clamp_chars(s.trim(), 240))
                        .filter(|s| !s.is_empty());
                    enqueue_command(data_dir, &AgentCommand::ClearActivity { message })?;
                    Ok("Cleared Dynamic Island live activity.".into())
                }
                "lunare_notify" => {
                    let body = clamp_chars(
                        args.get("body").and_then(|v| v.as_str()).unwrap_or("").trim(),
                        500,
                    );
                    if body.is_empty() {
                        return Err("body must not be empty".into());
                    }
                    let title = args
                        .get("title")
                        .and_then(|v| v.as_str())
                        .map(|s| clamp_chars(s.trim(), 80))
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "AI Agent".to_string());
                    let open_tab = match args.get("open_tab").and_then(|v| v.as_str()) {
                        Some(raw) if !raw.trim().is_empty() => {
                            let norm = normalize_tab_name(raw).ok_or_else(|| {
                                format!("Unknown open_tab '{raw}'. Valid: music, notifications, transfer, focus, capture, controls, settings.")
                            })?;
                            Some(norm.to_string())
                        }
                        _ => None,
                    };
                    enqueue_command(
                        data_dir,
                        &AgentCommand::Notify {
                            title: title.clone(),
                            body,
                            open_tab,
                        },
                    )?;
                    Ok(format!("Sent notification '{title}' to Dynamic Island."))
                }
                "lunare_timer" => {
                    let action = args
                        .get("action")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    if !matches!(action.as_str(), "start" | "pause" | "reset" | "set" | "break") {
                        return Err("action must be one of: start, pause, reset, set, break".into());
                    }
                    let minutes = parse_bounded_u64(&args, "minutes", 1, 180)?.map(|m| m as u16);
                    if action == "set" && minutes.is_none() {
                        return Err("minutes (1..180) is required when action='set'".into());
                    }
                    let message = args
                        .get("message")
                        .and_then(|v| v.as_str())
                        .map(|s| clamp_chars(s.trim(), 240))
                        .filter(|s| !s.is_empty());
                    enqueue_command(
                        data_dir,
                        &AgentCommand::Timer {
                            action: action.clone(),
                            minutes,
                            message,
                        },
                    )?;
                    Ok(format!("Queued timer action '{action}'."))
                }
                "lunare_media" => {
                    let action = args
                        .get("action")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    if !matches!(
                        action.as_str(),
                        "play_pause" | "next" | "previous" | "mute_toggle" | "set_volume" | "mic_mute" | "mic_unmute"
                    ) {
                        return Err("action must be one of: play_pause, next, previous, mute_toggle, set_volume, mic_mute, mic_unmute".into());
                    }
                    let volume = parse_bounded_u64(&args, "volume", 0, 100)?.map(|v| v as u8);
                    if action == "set_volume" && volume.is_none() {
                        return Err("volume (0..100) is required when action='set_volume'".into());
                    }
                    enqueue_command(
                        data_dir,
                        &AgentCommand::Media {
                            action: action.clone(),
                            volume,
                        },
                    )?;
                    Ok(format!("Queued media/audio action '{action}'."))
                }
                "lunare_todo" => handle_todo_action(data_dir, &args),
                "lunare_list_transfer" => handle_list_transfer(data_dir, &args),
                "lunare_get_status" => handle_get_status(data_dir, &args),
                "lunare_theme" => {
                    let raw = args.get("theme").and_then(|v| v.as_str()).unwrap_or("").trim();
                    let low = raw.to_ascii_lowercase();
                    if !matches!(low.as_str(), "obsidian" | "ambient" | "midnight" | "aurora") {
                        return Err("theme must be one of: obsidian, ambient, midnight, aurora".into());
                    }
                    let mut cfg = UiConfig::load(data_dir);
                    cfg.glass_theme = crate::state::normalize_glass_theme(&low).into();
                    cfg.save(data_dir).map_err(|e| format!("Failed saving theme: {e}"))?;
                    enqueue_command(data_dir, &AgentCommand::ReloadConfig)?;
                    Ok(format!("Switched Luna Land theme to '{}'.", cfg.glass_theme))
                }
                _ => Err(format!("Unknown tool: {name}")),
            })();

            match res {
                Ok(msg) => Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": msg }]
                    }
                })),
                Err(err) => Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "isError": true,
                        "content": [{ "type": "text", "text": err }]
                    }
                })),
            }
        }
        _ => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32601,
                "message": format!("Method not found: {method}")
            }
        })),
    }
}

pub fn run_mcp_server(data_dir: PathBuf) -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(trimmed) {
            Ok(req) => {
                if let Some(resp) = handle_mcp_request(&data_dir, &req) {
                    if let Ok(text) = serde_json::to_string(&resp) {
                        writeln!(stdout, "{text}")?;
                        stdout.flush()?;
                    }
                }
            }
            Err(_) => {
                writeln!(
                    stdout,
                    r#"{{"jsonrpc":"2.0","id":null,"error":{{"code":-32700,"message":"Parse error"}}}}"#
                )?;
                stdout.flush()?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::persist_notes;

    #[test]
    fn mcp_protocol_and_queue_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("lunare-mcp-test-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&tmp).unwrap();
        let sample = tmp.join("demo-build.zip");
        std::fs::write(&sample, b"hello lunare").unwrap();

        let init = handle_mcp_request(&tmp, &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"})).unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "luna-land");
        assert_eq!(init["result"]["serverInfo"]["version"], APP_VERSION);

        let tools = handle_mcp_request(&tmp, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 11);

        let drop_resp = handle_mcp_request(
            &tmp,
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "lunare_drop_file",
                    "arguments": {
                        "path": sample.to_string_lossy(),
                        "message": "Build selesai!",
                        "open_transfer": true
                    }
                }
            }),
        )
        .unwrap();
        assert!(drop_resp["result"]["isError"].is_null());

        let act_resp = handle_mcp_request(
            &tmp,
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "lunare_set_activity",
                    "arguments": { "title": "Building Release", "progress": 75 }
                }
            }),
        )
        .unwrap();
        assert!(act_resp["result"]["isError"].is_null());

        let cmds = drain_queue(&tmp);
        assert_eq!(cmds.len(), 2);
        assert!(matches!(&cmds[0], AgentCommand::DropFile { open_transfer: true, .. }));
        assert!(matches!(&cmds[1], AgentCommand::SetActivity { progress: Some(75), .. }));
        assert!(drain_queue(&tmp).is_empty());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn mcp_v2_notify_timer_media_tools_validate_and_queue() {
        let tmp = std::env::temp_dir().join(format!("lunare-mcp-v2-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&tmp).unwrap();

        let notify_ok = handle_mcp_request(
            &tmp,
            &json!({"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"lunare_notify","arguments":{"title":"CI","body":"Tests green","open_tab":"transfer"}}}),
        )
        .unwrap();
        assert!(notify_ok["result"]["isError"].is_null());

        let notify_bad = handle_mcp_request(
            &tmp,
            &json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"lunare_notify","arguments":{"body":"x","open_tab":"invalid_tab"}}}),
        )
        .unwrap();
        assert_eq!(notify_bad["result"]["isError"], true);

        let timer_ok = handle_mcp_request(
            &tmp,
            &json!({"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"lunare_timer","arguments":{"action":"start","minutes":30}}}),
        )
        .unwrap();
        assert!(timer_ok["result"]["isError"].is_null());

        let media_missing_vol = handle_mcp_request(
            &tmp,
            &json!({"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"lunare_media","arguments":{"action":"set_volume"}}}),
        )
        .unwrap();
        assert_eq!(media_missing_vol["result"]["isError"], true);

        let media_ok = handle_mcp_request(
            &tmp,
            &json!({"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"lunare_media","arguments":{"action":"set_volume","volume":60}}}),
        )
        .unwrap();
        assert!(media_ok["result"]["isError"].is_null());

        let cmds = drain_queue(&tmp);
        assert_eq!(cmds.len(), 3);
        assert!(matches!(&cmds[0], AgentCommand::Notify { open_tab: Some(t), .. } if t == "transfer"));
        assert!(matches!(&cmds[1], AgentCommand::Timer { action, minutes: Some(30), .. } if action == "start"));
        assert!(matches!(&cmds[2], AgentCommand::Media { action, volume: Some(60) } if action == "set_volume"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn mcp_v2_todo_transfer_and_status_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("lunare-mcp-state-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(tmp.join("files")).unwrap();

        let add = handle_mcp_request(
            &tmp,
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"lunare_todo","arguments":{"action":"add","title":"Fix Issue #5","daily":true,"time":"09:00"}}}),
        )
        .unwrap();
        assert!(add["result"]["isError"].is_null());

        let done = handle_mcp_request(
            &tmp,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"lunare_todo","arguments":{"action":"done","index":1}}}),
        )
        .unwrap();
        assert!(done["result"]["isError"].is_null());

        let file_id = Uuid::new_v4();
        std::fs::write(tmp.join("files").join(file_id.to_string()), b"png-bytes").unwrap();
        let entry = Entry { id: file_id, name: "bug.png".into(), bytes: 9, incoming: true, shared_with: None };
        crate::shared::persist_library(&tmp, &[entry]).unwrap();
        persist_notes(&tmp, &[Note::new(true, "Cek tombol login".into())]).unwrap();

        let transfer = handle_mcp_request(
            &tmp,
            &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"lunare_list_transfer","arguments":{"incoming_only":true,"limit":5}}}),
        )
        .unwrap();
        let tr_text = transfer["result"]["content"][0]["text"].as_str().unwrap();
        let tr_json: Value = serde_json::from_str(tr_text).unwrap();
        assert_eq!(tr_json["files"][0]["name"], "bug.png");
        assert_eq!(tr_json["notes"][0]["text"], "Cek tombol login");

        let snap = AgentStatusSnapshot {
            version: APP_VERSION.into(),
            updated_at_epoch: now_unix_epoch(),
            paired: true,
            direct_ap_active: false,
            expanded: false,
            active_activity: Some(AgentStatusActivity { title: "Testing".into(), detail: None, progress: Some(50) }),
            timer: AgentStatusTimer { running: true, is_break: false, remaining_sec: 1200, focus_minutes: 25 },
            media: AgentStatusMedia { available: true, title: "Nights".into(), artist: "Frank Ocean".into(), ..Default::default() },
            volume_pct: Some(42),
            muted: Some(false),
            mic_muted: Some(false),
            todo_total: 1,
            todo_done: 1,
            transfer_files_count: 1,
            notes_count: 1,
            glass_theme: "obsidian".into(),
        };
        write_status_snapshot(&tmp, &snap).unwrap();

        let status = handle_mcp_request(
            &tmp,
            &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"lunare_get_status","arguments":{"include_todos":true}}}),
        )
        .unwrap();
        let st_text = status["result"]["content"][0]["text"].as_str().unwrap();
        let st_json: Value = serde_json::from_str(st_text).unwrap();
        assert_eq!(st_json["media"]["title"], "Nights");
        assert_eq!(st_json["todos"]["done"], 1);
        assert_eq!(st_json["paired"], true);

        let clear = handle_mcp_request(
            &tmp,
            &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"lunare_todo","arguments":{"action":"clear_done"}}}),
        )
        .unwrap();
        assert!(clear["result"]["isError"].is_null());

        let theme = handle_mcp_request(
            &tmp,
            &json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"lunare_theme","arguments":{"theme":"ambient"}}}),
        )
        .unwrap();
        assert!(theme["result"]["isError"].is_null());
        assert_eq!(UiConfig::load(&tmp).glass_theme, "ambient");

        let cmds = drain_queue(&tmp);
        assert!(cmds.iter().all(|c| matches!(c, AgentCommand::ReloadConfig)));

        // Strict numeric range validation rejects negative / out-of-range args
        let bad_timer = handle_mcp_request(
            &tmp,
            &json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"lunare_timer","arguments":{"action":"set","minutes":-5}}}),
        )
        .unwrap();
        assert_eq!(bad_timer["result"]["isError"], true);

        let bad_vol = handle_mcp_request(
            &tmp,
            &json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"lunare_media","arguments":{"action":"set_volume","volume":150}}}),
        )
        .unwrap();
        assert_eq!(bad_vol["result"]["isError"], true);

        let bad_prog = handle_mcp_request(
            &tmp,
            &json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"lunare_set_activity","arguments":{"title":"Test","progress":120}}}),
        )
        .unwrap();
        assert_eq!(bad_prog["result"]["isError"], true);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
