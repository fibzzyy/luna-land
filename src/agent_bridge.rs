use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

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
}

fn queue_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("agent-queue")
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
        if let Ok(raw) = std::fs::read(&p) {
            if let Ok(cmd) = serde_json::from_slice::<AgentCommand>(&raw) {
                out.push(cmd);
            }
        }
        let _ = std::fs::remove_file(&p);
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

pub fn handle_mcp_request(data_dir: &Path, req: &Value) -> Option<Value> {
    let method = req.get("method").and_then(|m| m.as_str())?;
    let id = req.get("id").cloned();

    if id.is_none() {
        return None;
    }
    let id = id.unwrap();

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
                    } else {
                        let title = args.get("title").and_then(|v| v.as_str()).map(String::from);
                        enqueue_command(data_dir, &AgentCommand::SendNote { text, title })?;
                        Ok("Sent note to Luna Land Transfer.".into())
                    }
                }
                "lunare_set_activity" => {
                    let title = args.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                    if title.is_empty() {
                        Err("title must not be empty".into())
                    } else {
                        let detail = args.get("detail").and_then(|v| v.as_str()).map(String::from);
                        let progress = args
                            .get("progress")
                            .and_then(|v| v.as_u64())
                            .map(|n| n.min(100) as u8);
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
                    let message = args.get("message").and_then(|v| v.as_str()).map(String::from);
                    enqueue_command(data_dir, &AgentCommand::ClearActivity { message })?;
                    Ok("Cleared Dynamic Island live activity.".into())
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
        if let Ok(req) = serde_json::from_str::<Value>(trimmed) {
            if let Some(resp) = handle_mcp_request(&data_dir, &req) {
                if let Ok(text) = serde_json::to_string(&resp) {
                    writeln!(stdout, "{text}")?;
                    stdout.flush()?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_protocol_and_queue_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("lunare-mcp-test-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&tmp).unwrap();
        let sample = tmp.join("demo-build.zip");
        std::fs::write(&sample, b"hello lunare").unwrap();

        let init = handle_mcp_request(&tmp, &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"})).unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "luna-land");

        let tools = handle_mcp_request(&tmp, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 4);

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
}
