#![cfg_attr(windows, windows_subsystem = "windows")]

mod agent_bridge;
mod ai_client;
mod app_win;
mod desktop;
mod file_tools;
mod island_ui;
mod island_win;
mod shared;
mod state;
mod updater;
mod win_audio;
mod win_media;
mod win_notif;
mod win_system;
mod win_voice;
mod win_wifidirect;

use std::{
    error::Error,
    net::{Ipv4Addr, SocketAddrV4},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU16, AtomicU64, Ordering},
    },
};

use axum::{
    Json, Router,
    body::Body,
    extract::{Path as RoutePath, Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{delete, get, post},
};
use clap::{Parser, Subcommand};
use futures_util::StreamExt;
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use qrcode::{QrCode, render::svg};
use serde::Deserialize;
use tokio::{fs, io::AsyncWriteExt, net::TcpListener};
use tower::ServiceExt;
use tower_http::services::ServeFile;
use uuid::Uuid;

use shared::{App, Entry, Library, Note, Shared, persist_library, persist_notes};
use state::UiConfig;
use updater::{APP_VERSION, check_latest_release, cleanup_old_binary, download_and_install_update};

const MAX_FILE: u64 = 4 * 1024 * 1024 * 1024;
const MAX_TEXT: usize = 64 * 1024;
const PAGE: &str = include_str!("index.html");
const STYLE: &str = include_str!("style.css");
const SCRIPT: &str = include_str!("app.js");
const GEIST_WOFF2: &[u8] = include_bytes!("assets/geist-latin.woff2");
const BADGE_PNG: &[u8] = include_bytes!("assets/lunare-badge-128.png");
const APPLE_TOUCH_ICON: &[u8] = include_bytes!("assets/apple-touch-icon.png");
const ICON_192_PNG: &[u8] = include_bytes!("assets/icon-192.png");
const ICON_512_PNG: &[u8] = include_bytes!("assets/icon-512.png");

#[derive(Parser)]
#[command(name = "lunaland", version, about = "Luna Land")]
struct Args {
    #[command(subcommand)]
    command: Option<CliCommand>,
    #[arg(long, default_value_t = 46173)]
    desktop_port: u16,
    #[arg(long)]
    data_dir: Option<PathBuf>,
    #[arg(long)]
    headless: bool,
    #[arg(long)]
    background: bool,
    #[arg(long)]
    relaunch: bool,
    #[arg(long)]
    mcp: bool,
    #[arg(long)]
    render_preview: Option<PathBuf>,
}

#[derive(Subcommand)]
enum CliCommand {
    Send {
        path: PathBuf,
        #[arg(short, long)]
        message: Option<String>,
        #[arg(long)]
        open: bool,
    },
    Note {
        text: String,
        #[arg(short, long)]
        title: Option<String>,
    },
    Status {
        #[arg(short, long)]
        title: Option<String>,
        #[arg(short, long)]
        detail: Option<String>,
        #[arg(short, long)]
        progress: Option<u8>,
        #[arg(long)]
        clear: bool,
        #[arg(short, long)]
        message: Option<String>,
    },
    Toast {
        #[arg(short, long, default_value = "AI Agent")]
        title: String,
        body: String,
    },
    Timer {
        action: String,
        #[arg(short, long)]
        minutes: Option<u16>,
        #[arg(short = 'M', long)]
        message: Option<String>,
    },
    Media {
        action: String,
        #[arg(short, long)]
        volume: Option<u8>,
    },
    Todo {
        action: String,
        #[arg(short, long)]
        title: Option<String>,
        #[arg(short, long)]
        index: Option<usize>,
    },
    Theme {
        name: String,
    },
    Info,
}

pub type HttpError = (StatusCode, &'static str);
const NOT_FOUND: HttpError = (StatusCode::NOT_FOUND, "Link unavailable.");
const BAD_FILE: HttpError = (StatusCode::BAD_REQUEST, "Invalid file name.");
const IO_ERROR: HttpError = (StatusCode::INTERNAL_SERVER_ERROR, "Failed saving changes.");
const TOO_LARGE: HttpError = (StatusCode::PAYLOAD_TOO_LARGE, "Size exceeds limit.");

fn resolve_data_dir(custom: Option<PathBuf>) -> PathBuf {
    custom.unwrap_or_else(|| {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Lunare")
    })
}

fn detect_networks() -> (Vec<Ipv4Addr>, Option<Ipv4Addr>) {
    shared::detect_lan_networks()
}

fn load_app(directory: PathBuf) -> Result<Shared, Box<dyn Error>> {
    std::fs::create_dir_all(directory.join("files"))?;
    let files: Vec<Entry> = match std::fs::read(directory.join("library.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error.into()),
    };
    let notes: Vec<Note> = match std::fs::read(directory.join("notes.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    let (addresses, preferred) = detect_networks();
    let ui_config = UiConfig::load(&directory);
    // Clean up any orphan partial uploads from interrupted transfers
    let known_ids: std::collections::HashSet<String> = files.iter().map(|f| f.id.to_string()).collect();
    if let Ok(rd) = std::fs::read_dir(directory.join("files")) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().into_owned();
            if !known_ids.contains(&name) {
                let _ = std::fs::remove_file(ent.path());
            }
        }
    }
    Ok(Arc::new(App {
        directory,
        library: Mutex::new(Library {
            files,
            notes,
            ..Library::default()
        }),
        config: Mutex::new(ui_config),
        last_update: Mutex::new(None),
        phone_port: AtomicU16::new(0),
        phone_gen: AtomicU64::new(0),
        phone_shutdown: Mutex::new(None),
        direct_ap: Mutex::new(None),
        addresses,
        preferred,
    }))
}

fn install_panic_hook(data_dir: PathBuf) {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::fs::create_dir_all(&data_dir);
        let log_path = data_dir.join("crash.log");
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".into());
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".into()
        };
        let now = win_system::local_time();
        let entry = format!(
            "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] v{APP_VERSION} panic at {loc}: {msg}\n",
            now.year, now.month, now.day, now.hour, now.minute, now.second
        );
        if std::fs::metadata(&log_path).map(|m| m.len()).unwrap_or(0) > 256 * 1024 {
            let _ = std::fs::write(&log_path, entry.as_bytes());
        } else if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
        {
            use std::io::Write;
            let _ = f.write_all(entry.as_bytes());
        }
        prev(info);
    }));
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();
    #[cfg(windows)]
    if args.relaunch {
        island_win::wait_for_previous_instance_exit(5_000);
    }
    cleanup_old_binary();

    if let Some(out_dir) = args.render_preview {
        island_win::render_preview_suite(&out_dir)?;
        return Ok(());
    }

    let data_dir = resolve_data_dir(args.data_dir.clone());
    install_panic_hook(data_dir.clone());

    if args.mcp {
        agent_bridge::run_mcp_server(data_dir)?;
        return Ok(());
    }

    if let Some(cmd) = args.command {
        #[cfg(windows)]
        {
            unsafe extern "system" {
                fn AttachConsole(dw_process_id: u32) -> i32;
            }
            const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
            unsafe {
                let _ = AttachConsole(ATTACH_PARENT_PROCESS);
            }
        }
        let agent_cmd = match cmd {
            CliCommand::Send { path, message, open } => {
                if !path.is_file() {
                    return Err(format!("File not found: {}", path.display()).into());
                }
                let abs = std::fs::canonicalize(&path).unwrap_or(path);
                agent_bridge::AgentCommand::DropFile {
                    path: abs.to_string_lossy().into_owned(),
                    message,
                    open_transfer: open,
                }
            }
            CliCommand::Note { text, title } => agent_bridge::AgentCommand::SendNote { text, title },
            CliCommand::Status {
                title,
                detail,
                progress,
                clear,
                message,
            } => {
                if clear || title.is_none() {
                    agent_bridge::AgentCommand::ClearActivity { message }
                } else {
                    agent_bridge::AgentCommand::SetActivity {
                        title: title.unwrap_or_default(),
                        detail,
                        progress: progress.map(|p| p.min(100)),
                    }
                }
            }
            CliCommand::Toast { title, body } => agent_bridge::AgentCommand::Toast { title, body },
            CliCommand::Timer { action, minutes, message } => {
                let req = serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "lunare_timer",
                        "arguments": {
                            "action": action,
                            "minutes": minutes,
                            "message": message,
                        }
                    }
                });
                if let Some(resp) = agent_bridge::handle_mcp_request(&data_dir, &req) {
                    if let Some(txt) = resp["result"]["content"][0]["text"].as_str() {
                        if resp["result"]["isError"] == true {
                            return Err(txt.into());
                        }
                        println!("{txt}");
                    }
                }
                return Ok(());
            }
            CliCommand::Media { action, volume } => {
                let req = serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "lunare_media",
                        "arguments": {
                            "action": action,
                            "volume": volume,
                        }
                    }
                });
                if let Some(resp) = agent_bridge::handle_mcp_request(&data_dir, &req) {
                    if let Some(txt) = resp["result"]["content"][0]["text"].as_str() {
                        if resp["result"]["isError"] == true {
                            return Err(txt.into());
                        }
                        println!("{txt}");
                    }
                }
                return Ok(());
            }
            CliCommand::Todo { action, title, index } => {
                let res = agent_bridge::handle_todo_action(
                    &data_dir,
                    &serde_json::json!({
                        "action": action,
                        "title": title,
                        "index": index,
                    }),
                )
                .map_err(|e| std::io::Error::other(e))?;
                println!("{res}");
                return Ok(());
            }
            CliCommand::Theme { name } => {
                let req = serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "lunare_theme",
                        "arguments": { "theme": name }
                    }
                });
                if let Some(resp) = agent_bridge::handle_mcp_request(&data_dir, &req) {
                    if let Some(txt) = resp["result"]["content"][0]["text"].as_str() {
                        if resp["result"]["isError"] == true {
                            return Err(txt.into());
                        }
                        println!("{txt}");
                    }
                }
                return Ok(());
            }
            CliCommand::Info => {
                let req = serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "lunare_get_status",
                        "arguments": { "include_todos": true }
                    }
                });
                if let Some(resp) = agent_bridge::handle_mcp_request(&data_dir, &req) {
                    if let Some(txt) = resp["result"]["content"][0]["text"].as_str() {
                        println!("{txt}");
                    }
                }
                return Ok(());
            }
        };
        agent_bridge::enqueue_command(&data_dir, &agent_cmd)
            .map_err(|e| std::io::Error::other(e))?;
        return Ok(());
    }

    #[cfg(windows)]
    if !args.headless {
        if island_win::focus_existing_app() {
            return Ok(());
        }
        let app = load_app(data_dir)?;
        island_win::run(app, !args.background)?;
        return Ok(());
    }

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(async_headless(args))
}

async fn async_headless(args: Args) -> Result<(), Box<dyn Error>> {
    let app = load_app(resolve_data_dir(args.data_dir))?;
    let desk_address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, args.desktop_port);
    let desktop = TcpListener::bind(desk_address).await?;
    let phone = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)).await?;
    let desktop_port = desktop.local_addr()?.port();
    let phone_port = phone.local_addr()?.port();
    app.phone_port.store(phone_port, Ordering::SeqCst);

    let desktop_key = Uuid::new_v4().simple().to_string();
    let url = format!("http://127.0.0.1:{desktop_port}/{desktop_key}/");

    let desktop_router = Router::new()
        .route(&format!("/{desktop_key}/"), get(|| async { page("desktop") }))
        .nest(
            &format!("/{desktop_key}"),
            assets()
                .route("/api/state", get(desktop_state))
                .route("/api/pair", post(pair).delete(unpair))
                .route("/api/qr/{ip}", get(qr))
                .route("/api/matrix/{ip}", get(matrix))
                .route("/api/files", post(desktop_upload))
                .route("/api/files/{id}", get(desktop_download).put(share_file).delete(remove_file))
                .route("/api/notes", post(desktop_note).delete(desktop_clear_notes))
                .route("/api/notes/{id}", delete(desktop_delete_note))
                .route("/api/action/{action}", post(desktop::action))
                .route("/api/devices", get(desktop::devices))
                .route("/api/downloads", get(desktop::downloads))
                .route("/api/media", get(desktop::media))
                .route("/api/metrics", get(metrics))
                .route("/api/config", get(get_config).post(save_config))
                .route("/api/update/check", post(api_update_check))
                .route("/api/update/apply", post(api_update_apply)),
        )
        .with_state(app.clone());

    let p_router = phone_router(app);

    println!("Luna Land: {url}");
    println!("Port ponsel: {phone_port}");
    tokio::select! {
        result = axum::serve(desktop, desktop_router) => result?,
        result = axum::serve(phone, p_router) => result?,
        _ = tokio::signal::ctrl_c() => {},
    }
    Ok(())
}

pub fn phone_router(app: Shared) -> Router {
    Router::new()
        .route("/", get(phone_root_restore))
        .route("/apple-touch-icon.png", get(apple_touch_icon))
        .route("/apple-touch-icon-precomposed.png", get(apple_touch_icon))
        .route("/apple-touch-icon-180x180.png", get(apple_touch_icon))
        .route("/icon-192.png", get(icon_192_png))
        .route("/icon-512.png", get(icon_512_png))
        .route("/favicon.ico", get(apple_touch_icon))
        .route("/{key}", get(phone_redirect))
        .route("/{key}/", get(phone_page))
        .route("/{key}/style.css", get(style))
        .route("/{key}/app.js", get(script))
        .route("/{key}/sw.js", get(service_worker))
        .route("/{key}/geist-latin.woff2", get(geist_font))
        .route("/{key}/lunare-badge.png", get(badge_png))
        .route("/{key}/apple-touch-icon.png", get(apple_touch_icon))
        .route("/{key}/icon-192.png", get(icon_192_png))
        .route("/{key}/icon-512.png", get(icon_512_png))
        .route("/{key}/manifest.json", get(manifest_json_for_key))
        .route("/{key}/api/state", get(phone_state))
        .route("/{key}/api/files", post(phone_upload))
        .route("/{key}/api/files/{id}", get(phone_download))
        .route("/{key}/api/notes", post(phone_note).delete(phone_clear_notes))
        .route("/{key}/api/notes/{id}", delete(phone_delete_note))
        .with_state(app)
}

fn assets() -> Router<Shared> {
    Router::new()
        .route("/style.css", get(style))
        .route("/app.js", get(script))
        .route("/sw.js", get(service_worker))
        .route("/geist-latin.woff2", get(geist_font))
        .route("/lunare-badge.png", get(badge_png))
        .route("/apple-touch-icon.png", get(apple_touch_icon))
        .route("/icon-192.png", get(icon_192_png))
        .route("/icon-512.png", get(icon_512_png))
        .route("/manifest.json", get(manifest_json))
}

fn page(mode: &str) -> impl IntoResponse {
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'self'; img-src 'self' blob: data:; media-src 'self' blob:; style-src 'self'; font-src 'self'; connect-src 'self'; worker-src 'self'; frame-ancestors 'none'; base-uri 'none'",
            ),
        ],
        Html(PAGE.replace("{{MODE}}", mode)),
    )
}

async fn style() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], STYLE)
}

async fn script() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], SCRIPT)
}

async fn manifest_json() -> impl IntoResponse {
    const MANIFEST: &str = r##"{"name":"Luna Land","short_name":"Luna Land","start_url":"./","scope":"./","display":"standalone","orientation":"portrait","background_color":"#f5f5f2","theme_color":"#f5f5f2","icons":[{"src":"icon-192.png","sizes":"192x192","type":"image/png","purpose":"any maskable"},{"src":"icon-512.png","sizes":"512x512","type":"image/png","purpose":"any maskable"}]}"##;
    (
        [
            (header::CONTENT_TYPE, "application/manifest+json; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        MANIFEST,
    )
}

async fn manifest_json_for_key(RoutePath(key): RoutePath<String>) -> impl IntoResponse {
    let safe_key: String = key.chars().filter(|c| c.is_ascii_alphanumeric()).take(64).collect();
    let start = format!("/{safe_key}/");
    let body = serde_json::json!({
        "id": start,
        "name": "Luna Land",
        "short_name": "Luna Land",
        "description": "Transfer file & teks offline instan ke laptop.",
        "start_url": start,
        "scope": start,
        "display": "standalone",
        "orientation": "portrait",
        "background_color": "#f5f5f2",
        "theme_color": "#f5f5f2",
        "icons": [
            { "src": "icon-192.png", "sizes": "192x192", "type": "image/png", "purpose": "any maskable" },
            { "src": "icon-512.png", "sizes": "512x512", "type": "image/png", "purpose": "any maskable" }
        ]
    })
    .to_string();
    (
        [
            (header::CONTENT_TYPE, "application/manifest+json; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
}

async fn service_worker() -> impl IntoResponse {
    const SW: &str = r#"const CACHE='lunaland-shell-v2';const ASSETS=['./','style.css','app.js','geist-latin.woff2','lunare-badge.png','icon-192.png'];self.addEventListener('install',e=>{e.waitUntil(caches.open(CACHE).then(c=>c.addAll(ASSETS)).catch(()=>{}));self.skipWaiting();});self.addEventListener('activate',e=>{e.waitUntil(caches.keys().then(ks=>Promise.all(ks.filter(k=>k!==CACHE).map(k=>caches.delete(k)))));self.clients.claim();});self.addEventListener('fetch',e=>{const u=new URL(e.request.url);if(e.request.method!=='GET'||u.pathname.includes('/api/'))return;e.respondWith(fetch(e.request).catch(()=>caches.match(e.request)));});"#;
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        SW,
    )
}

async fn phone_root_restore() -> impl IntoResponse {
    const RESTORE_HTML: &str = r#"<!doctype html><html lang="id"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Luna Land</title><style>body{margin:0;min-height:100vh;display:grid;place-items:center;background:#f5f5f2;color:#141413;font:500 15px/1.5 -apple-system,BlinkMacSystemFont,sans-serif;text-align:center;padding:24px}</style></head><body><div><strong>Luna Land</strong><p style="color:#666;font-size:13px">Scan QR di laptop Luna Land sekali untuk membuka sesi.</p></div><script>try{const s=JSON.parse(localStorage.getItem('lunaland-saved-session')||'null');if(s&&s.path&&/^\/[a-zA-Z0-9]+\/$/.test(s.path)){location.replace(s.path);}}catch{}</script></body></html>"#;
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(RESTORE_HTML),
    )
}

async fn apple_touch_icon() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        APPLE_TOUCH_ICON,
    )
}

async fn icon_192_png() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        ICON_192_PNG,
    )
}

async fn icon_512_png() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        ICON_512_PNG,
    )
}

async fn geist_font() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "font/woff2"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        GEIST_WOFF2,
    )
}

async fn badge_png() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        BADGE_PNG,
    )
}

async fn metrics(State(app): State<Shared>) -> impl IntoResponse {
    let mem = win_system::memory_metrics();
    let cfg = app.config.lock().unwrap().clone();
    Json(serde_json::json!({
        "version": APP_VERSION,
        "privateMb": (mem.private_mb * 100.0).round() / 100.0,
        "workingSetMb": (mem.working_set_mb * 100.0).round() / 100.0,
        "privateBytes": mem.private_bytes,
        "repo": cfg.update_repo
    }))
}

async fn get_config(State(app): State<Shared>) -> impl IntoResponse {
    let cfg = app.config.lock().unwrap().export_sanitized();
    Json(cfg)
}

async fn save_config(
    State(app): State<Shared>,
    Json(mut incoming): Json<UiConfig>,
) -> Result<StatusCode, HttpError> {
    incoming.normalize();
    {
        let mut guard = app.config.lock().unwrap();
        // Preserve local secrets and official update_repo when not explicitly provided
        if incoming.ai_api_key.trim().is_empty() {
            incoming.ai_api_key = guard.ai_api_key.clone();
        }
        if incoming.saved_pairing_key.trim().is_empty() {
            incoming.saved_pairing_key = guard.saved_pairing_key.clone();
        }
        if incoming.saved_direct_ssid.trim().is_empty() {
            incoming.saved_direct_ssid = guard.saved_direct_ssid.clone();
        }
        if incoming.saved_direct_pass.trim().is_empty() {
            incoming.saved_direct_pass = guard.saved_direct_pass.clone();
        }
        incoming.update_repo = guard.update_repo.clone();
        *guard = incoming.clone();
    }
    incoming.save(&app.directory).map_err(|_| IO_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn api_update_check(State(app): State<Shared>) -> impl IntoResponse {
    let repo = app.config.lock().unwrap().update_repo.clone();
    let res = tokio::task::spawn_blocking(move || check_latest_release(&repo))
        .await
        .unwrap_or_else(|_| Err("Task failed".into()));
    match res {
        Ok(info) => {
            *app.last_update.lock().unwrap() = Some(info.clone());
            (StatusCode::OK, Json(serde_json::json!({ "ok": true, "release": info })))
        }
        Err(err) => (StatusCode::OK, Json(serde_json::json!({ "ok": false, "error": err }))),
    }
}

async fn api_update_apply(State(app): State<Shared>) -> impl IntoResponse {
    let Some(info) = app.last_update.lock().unwrap().clone() else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "error": "Check for updates first." })),
        );
    };
    let Some(url) = info.asset_url else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "error": "No Windows .exe asset found in release." })),
        );
    };
    let name = info.asset_name.unwrap_or_else(|| "Lunare-Dynamic-Island.exe".into());
    let dir = app.directory.clone();
    let res = tokio::task::spawn_blocking(move || download_and_install_update(&url, &name, &dir, |_| {}))
        .await
        .unwrap_or_else(|_| Err("Install task failed".into()));
    match res {
        Ok(msg) => {
            tokio::spawn(async {
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                std::process::exit(0);
            });
            (StatusCode::OK, Json(serde_json::json!({ "ok": true, "message": msg })))
        }
        Err(err) => (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({ "ok": false, "error": err })),
        ),
    }
}

async fn phone_redirect(
    State(app): State<Shared>,
    RoutePath(key): RoutePath<String>,
) -> Result<axum::response::Redirect, HttpError> {
    authorize(&app, &key)?;
    Ok(axum::response::Redirect::temporary(&format!("/{key}/")))
}

async fn phone_page(
    State(app): State<Shared>,
    RoutePath(key): RoutePath<String>,
) -> Result<impl IntoResponse, HttpError> {
    authorize(&app, &key)?;
    Ok(page("phone"))
}

fn authorize(app: &App, key: &str) -> Result<(), HttpError> {
    if app.library.lock().unwrap().pairing.as_deref() == Some(key) {
        Ok(())
    } else {
        Err(NOT_FOUND)
    }
}

async fn desktop_state(State(app): State<Shared>) -> impl IntoResponse {
    let library = app.library.lock().unwrap();
    Json(serde_json::json!({
        "files": library.files,
        "notes": library.notes,
        "pairing": library.pairing,
        "addresses": app.addresses,
        "preferred": app.preferred,
        "phonePort": app.phone_port.load(Ordering::SeqCst)
    }))
}

async fn pair(State(app): State<Shared>) -> StatusCode {
    let mut library = app.library.lock().unwrap();
    if library.pairing.is_none() {
        library.pairing = Some(Uuid::new_v4().simple().to_string());
        library.notes.clear();
    }
    StatusCode::NO_CONTENT
}

async fn unpair(State(app): State<Shared>) -> StatusCode {
    let mut library = app.library.lock().unwrap();
    library.pairing = None;
    library.notes.clear();
    StatusCode::NO_CONTENT
}

async fn matrix(
    State(app): State<Shared>,
    RoutePath(ip): RoutePath<Ipv4Addr>,
) -> Result<Json<Vec<bool>>, HttpError> {
    let library = app.library.lock().unwrap();
    let key = library
        .pairing
        .as_ref()
        .filter(|_| app.addresses.contains(&ip))
        .ok_or(NOT_FOUND)?;
    let port = app.phone_port.load(Ordering::SeqCst);
    let code = QrCode::new(format!("http://{ip}:{port}/{key}/")).map_err(|_| IO_ERROR)?;
    Ok(Json(code.to_colors().iter().map(|&c| c == qrcode::Color::Dark).collect()))
}

async fn qr(
    State(app): State<Shared>,
    RoutePath(ip): RoutePath<Ipv4Addr>,
) -> Result<impl IntoResponse, HttpError> {
    let library = app.library.lock().unwrap();
    let key = library
        .pairing
        .as_ref()
        .filter(|_| app.addresses.contains(&ip))
        .ok_or(NOT_FOUND)?;
    let port = app.phone_port.load(Ordering::SeqCst);
    let link = format!("http://{ip}:{port}/{key}/");
    let code = QrCode::new(link.as_bytes()).map_err(|_| IO_ERROR)?;
    let svg = code.render::<svg::Color>().min_dimensions(260, 260).build();
    Ok((
        [(header::CONTENT_TYPE, "image/svg+xml"), (header::CACHE_CONTROL, "no-store")],
        svg,
    ))
}

async fn phone_state(
    State(app): State<Shared>,
    RoutePath(key): RoutePath<String>,
) -> Result<impl IntoResponse, HttpError> {
    let library = app.library.lock().unwrap();
    if library.pairing.as_deref() != Some(&key) {
        return Err(NOT_FOUND);
    }
    let files = library
        .files
        .iter()
        .filter(|entry| entry.shared_with.as_deref() == Some(&key))
        .map(|entry| serde_json::json!({"id": entry.id, "bytes": entry.bytes, "name": entry.name}))
        .collect::<Vec<_>>();
    Ok(Json(serde_json::json!({"files": files, "notes": library.notes})))
}

fn file_name(request: &Request) -> Result<String, HttpError> {
    let encoded = request
        .headers()
        .get("x-lunare-filename")
        .and_then(|name| name.to_str().ok())
        .ok_or(BAD_FILE)?;
    let decoded = percent_decode_str(encoded).decode_utf8().map_err(|_| BAD_FILE)?;
    let name = decoded.trim();
    if name.is_empty()
        || name.len() > 1024
        || name == "."
        || name == ".."
        || name.chars().any(|ch| ch.is_control() || ch == '/' || ch == '\\')
    {
        return Err(BAD_FILE);
    }
    Ok(name.to_owned())
}

async fn desktop_upload(
    State(app): State<Shared>,
    request: Request,
) -> Result<impl IntoResponse, HttpError> {
    let share = request
        .headers()
        .get("x-lunare-share")
        .is_some_and(|value| value == "yes");
    store_file(&app, None, share, request).await
}

async fn phone_upload(
    State(app): State<Shared>,
    RoutePath(key): RoutePath<String>,
    request: Request,
) -> Result<impl IntoResponse, HttpError> {
    authorize(&app, &key)?;
    store_file(&app, Some(&key), false, request).await
}

async fn write_upload(mut file: fs::File, body: Body) -> Result<u64, HttpError> {
    let mut bytes = 0u64;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| (StatusCode::BAD_REQUEST, "Upload interrupted."))?;
        bytes = bytes
            .checked_add(chunk.len() as u64)
            .filter(|size| *size <= MAX_FILE)
            .ok_or(TOO_LARGE)?;
        file.write_all(&chunk).await.map_err(|_| IO_ERROR)?;
    }
    file.flush().await.map_err(|_| IO_ERROR)?;
    Ok(bytes)
}

struct UploadCleanupGuard {
    path: PathBuf,
    committed: bool,
}

impl Drop for UploadCleanupGuard {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

async fn store_file(
    app: &App,
    from: Option<&str>,
    share: bool,
    request: Request,
) -> Result<(StatusCode, Json<Entry>), HttpError> {
    let name = file_name(&request)?;
    let id = Uuid::new_v4();
    let path = app.directory.join("files").join(id.to_string());
    let mut cleanup = UploadCleanupGuard {
        path: path.clone(),
        committed: false,
    };
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .await
        .map_err(|_| IO_ERROR)?;
    let bytes = write_upload(file, request.into_body()).await?;
    let mut library = app.library.lock().unwrap();
    if from.is_some() && library.pairing.as_deref() != from {
        return Err(NOT_FOUND);
    }
    let shared_with = if share { library.pairing.clone() } else { None };
    let entry = Entry {
        id,
        name,
        bytes,
        incoming: from.is_some(),
        shared_with,
    };
    library.files.push(entry.clone());
    if persist_library(&app.directory, &library.files).is_err() {
        library.files.pop();
        return Err(IO_ERROR);
    }
    cleanup.committed = true;
    Ok((StatusCode::CREATED, Json(entry)))
}

async fn share_file(
    State(app): State<Shared>,
    RoutePath(id): RoutePath<Uuid>,
) -> Result<StatusCode, HttpError> {
    let mut library = app.library.lock().unwrap();
    let key = library
        .pairing
        .clone()
        .ok_or((StatusCode::CONFLICT, "Start phone pairing first."))?;
    let mut files = library.files.clone();
    let entry = files.iter_mut().find(|file| file.id == id).ok_or(NOT_FOUND)?;
    entry.shared_with = Some(key);
    persist_library(&app.directory, &files).map_err(|_| IO_ERROR)?;
    library.files = files;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_file(
    State(app): State<Shared>,
    RoutePath(id): RoutePath<Uuid>,
) -> Result<StatusCode, HttpError> {
    {
        let mut library = app.library.lock().unwrap();
        let files: Vec<_> = library.files.iter().filter(|file| file.id != id).cloned().collect();
        if files.len() == library.files.len() {
            return Err(NOT_FOUND);
        }
        persist_library(&app.directory, &files).map_err(|_| IO_ERROR)?;
        library.files = files;
    }
    let _ = fs::remove_file(app.directory.join("files").join(id.to_string())).await;
    let _ = fs::remove_dir_all(app.directory.join("stash").join(id.to_string())).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn desktop_download(
    State(app): State<Shared>,
    RoutePath(id): RoutePath<Uuid>,
    request: Request,
) -> Result<Response, HttpError> {
    download(&app, id, None, request).await
}

async fn phone_download(
    State(app): State<Shared>,
    RoutePath((key, id)): RoutePath<(String, Uuid)>,
    request: Request,
) -> Result<Response, HttpError> {
    download(&app, id, Some(&key), request).await
}

async fn download(
    app: &App,
    id: Uuid,
    key: Option<&str>,
    request: Request,
) -> Result<Response, HttpError> {
    let entry = {
        let library = app.library.lock().unwrap();
        if key.is_some() && library.pairing.as_deref() != key {
            return Err(NOT_FOUND);
        }
        library
            .files
            .iter()
            .find(|file| file.id == id && (key.is_none() || file.shared_with.as_deref() == key))
            .cloned()
            .ok_or(NOT_FOUND)?
    };
    let mime = "application/octet-stream".parse().expect("valid MIME");
    let result = ServeFile::new_with_mime(app.directory.join("files").join(id.to_string()), &mime)
        .ignore_multi_range_requests(true)
        .oneshot(request)
        .await
        .expect("infallible file service");
    if !result.status().is_success()
        && result.status() != StatusCode::PARTIAL_CONTENT
        && result.status() != StatusCode::NOT_MODIFIED
    {
        return Err(NOT_FOUND);
    }
    let fallback: String = entry
        .name
        .chars()
        .map(|ch| match ch {
            '"' | '%' | '\\' => '_',
            ' '..='~' => ch,
            _ => '_',
        })
        .collect();
    let encoded = utf8_percent_encode(&entry.name, NON_ALPHANUMERIC);
    let mut response = result.map(Body::new);
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!(
            "attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}"
        ))
        .map_err(|_| BAD_FILE)?,
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(response)
}

#[derive(Deserialize)]
struct TextBody {
    text: String,
}

async fn desktop_note(
    State(app): State<Shared>,
    Json(body): Json<TextBody>,
) -> Result<StatusCode, HttpError> {
    note(&app, None, body.text)
}

async fn phone_note(
    State(app): State<Shared>,
    RoutePath(key): RoutePath<String>,
    Json(body): Json<TextBody>,
) -> Result<StatusCode, HttpError> {
    note(&app, Some(&key), body.text)
}

fn note(app: &App, key: Option<&str>, text: String) -> Result<StatusCode, HttpError> {
    if text.len() > MAX_TEXT {
        return Err(TOO_LARGE);
    }
    if text.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Write a message first."));
    }
    let mut library = app.library.lock().unwrap();
    if key.is_some() && library.pairing.as_deref() != key {
        return Err(NOT_FOUND);
    }
    if library.notes.len() == 30 {
        library.notes.remove(0);
    }
    library.notes.push(Note::new(key.is_some(), text));
    let _ = persist_notes(&app.directory, &library.notes);
    Ok(StatusCode::NO_CONTENT)
}

async fn desktop_delete_note(
    State(app): State<Shared>,
    RoutePath(id): RoutePath<Uuid>,
) -> Result<StatusCode, HttpError> {
    remove_note(&app, None, id)
}

async fn phone_delete_note(
    State(app): State<Shared>,
    RoutePath((key, id)): RoutePath<(String, Uuid)>,
) -> Result<StatusCode, HttpError> {
    remove_note(&app, Some(&key), id)
}

fn remove_note(app: &App, key: Option<&str>, id: Uuid) -> Result<StatusCode, HttpError> {
    let mut library = app.library.lock().unwrap();
    if key.is_some() && library.pairing.as_deref() != key {
        return Err(NOT_FOUND);
    }
    let before = library.notes.len();
    library.notes.retain(|n| n.id != id);
    if library.notes.len() == before {
        return Err(NOT_FOUND);
    }
    let _ = persist_notes(&app.directory, &library.notes);
    Ok(StatusCode::NO_CONTENT)
}

async fn desktop_clear_notes(State(app): State<Shared>) -> Result<StatusCode, HttpError> {
    clear_notes_http(&app, None)
}

async fn phone_clear_notes(
    State(app): State<Shared>,
    RoutePath(key): RoutePath<String>,
) -> Result<StatusCode, HttpError> {
    clear_notes_http(&app, Some(&key))
}

fn clear_notes_http(app: &App, key: Option<&str>) -> Result<StatusCode, HttpError> {
    let mut library = app.library.lock().unwrap();
    if key.is_some() && library.pairing.as_deref() != key {
        return Err(NOT_FOUND);
    }
    library.notes.clear();
    let _ = persist_notes(&app.directory, &library.notes);
    Ok(StatusCode::NO_CONTENT)
}
