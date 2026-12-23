use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::state::UiConfig;
use crate::updater::UpdateCheckResult;
use crate::win_wifidirect::{DirectApHandle, DirectApInfo};

pub const PREFERRED_PHONE_PORT: u16 = 51820;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Entry {
    pub id: Uuid,
    pub name: String,
    pub bytes: u64,
    pub incoming: bool,
    pub shared_with: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Note {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    pub incoming: bool,
    pub text: String,
}

impl Note {
    pub fn new(incoming: bool, text: String) -> Self {
        Self {
            id: Uuid::new_v4(),
            incoming,
            text,
        }
    }
}

#[derive(Default)]
pub struct Library {
    pub files: Vec<Entry>,
    pub notes: Vec<Note>,
    pub pairing: Option<String>,
}

pub struct App {
    pub directory: PathBuf,
    pub library: Mutex<Library>,
    pub config: Mutex<UiConfig>,
    pub last_update: Mutex<Option<UpdateCheckResult>>,
    pub phone_port: AtomicU16,
    pub phone_shutdown: Mutex<Option<oneshot::Sender<()>>>,
    pub direct_ap: Mutex<Option<DirectApHandle>>,
    pub addresses: Vec<Ipv4Addr>,
    pub preferred: Option<Ipv4Addr>,
}

pub type Shared = Arc<App>;

pub fn ensure_phone_server_started(app: &Shared) {
    if app.phone_port.load(Ordering::SeqCst) > 0 {
        return;
    }
    let mut guard = app.phone_shutdown.lock().unwrap();
    if app.phone_port.load(Ordering::SeqCst) > 0 {
        return;
    }
    let (port_tx, port_rx) = std::sync::mpsc::channel();
    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    *guard = Some(stop_tx);
    let app_clone = app.clone();
    std::thread::spawn(move || {
        if let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
            rt.block_on(async move {
                let bound = match tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, PREFERRED_PHONE_PORT)).await {
                    Ok(l) => Ok(l),
                    Err(_) => tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).await,
                };
                if let Ok(listener) = bound {
                    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
                    app_clone.phone_port.store(port, Ordering::SeqCst);
                    let _ = port_tx.send(port);
                    let router = crate::phone_router(app_clone.clone());
                    let _ = axum::serve(listener, router)
                        .with_graceful_shutdown(async move {
                            let _ = stop_rx.await;
                        })
                        .await;
                    app_clone.phone_port.store(0, Ordering::SeqCst);
                } else {
                    let _ = port_tx.send(0);
                }
            });
        } else {
            let _ = port_tx.send(0);
        }
        crate::win_system::trim_working_set();
    });
    let _ = port_rx.recv_timeout(std::time::Duration::from_secs(2));
}

pub fn activate_saved_pairing(app: &Shared) -> String {
    ensure_phone_server_started(app);
    let key = {
        let mut cfg = app.config.lock().unwrap();
        cfg.ensure_saved_pairing_key(&app.directory)
    };
    let mut lib = app.library.lock().unwrap();
    lib.pairing = Some(key.clone());
    key
}

pub fn reset_saved_pairing_session(app: &Shared) -> bool {
    let was_direct = current_direct_ap(app).is_some();
    let new_key = {
        let mut cfg = app.config.lock().unwrap();
        cfg.reset_saved_pairing(&app.directory)
    };
    {
        let mut lib = app.library.lock().unwrap();
        if lib.pairing.is_some() {
            lib.pairing = Some(new_key);
        }
    }
    if was_direct {
        if let Some(ap) = app.direct_ap.lock().unwrap().take() {
            ap.stop();
        }
        let _ = start_direct_offline(app);
        return true;
    }
    false
}

pub fn start_direct_offline(app: &Shared) -> Result<DirectApInfo, String> {
    let saved_creds = {
        let mut cfg = app.config.lock().unwrap();
        cfg.ensure_saved_direct_creds(&app.directory)
    };
    let info = if let Some(existing) = current_direct_ap(app) {
        existing
    } else {
        let handle = DirectApHandle::start(Some(saved_creds))?;
        let info = handle.info.clone();
        *app.direct_ap.lock().unwrap() = Some(handle);
        info
    };
    activate_saved_pairing(app);
    if !crate::win_system::is_public_firewall_allowed() {
        let _ = crate::win_system::request_public_firewall_allow();
    }
    Ok(info)
}

pub fn current_direct_ap(app: &App) -> Option<DirectApInfo> {
    app.direct_ap.lock().unwrap().as_ref().map(|h| h.info.clone())
}

pub fn stop_phone_server(app: &Shared) {
    if let Some(ap) = app.direct_ap.lock().unwrap().take() {
        ap.stop();
    }
    if let Some(tx) = app.phone_shutdown.lock().unwrap().take() {
        let _ = tx.send(());
    }
    app.phone_port.store(0, Ordering::SeqCst);
}

pub fn delete_note_by_id(app: &App, id: Uuid) -> bool {
    let mut lib = app.library.lock().unwrap();
    let before = lib.notes.len();
    lib.notes.retain(|n| n.id != id);
    lib.notes.len() != before
}

pub fn clear_all_notes(app: &App) {
    let mut lib = app.library.lock().unwrap();
    lib.notes.clear();
}

pub fn persist_library(directory: &Path, files: &[Entry]) -> std::io::Result<()> {
    let tmp = directory.join("library.next");
    let data = serde_json::to_vec(files).unwrap_or_default();
    std::fs::write(&tmp, data)?;
    std::fs::rename(tmp, directory.join("library.json"))?;
    Ok(())
}

pub fn add_local_file(app: &App, src_path: &Path, auto_share: bool) -> Result<Entry, String> {
    let name = src_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Invalid file name".to_string())?
        .to_string();
    let id = Uuid::new_v4();
    let dest = app.directory.join("files").join(id.to_string());
    let bytes = std::fs::copy(src_path, &dest).map_err(|e| e.to_string())?;
    let mut lib = app.library.lock().unwrap();
    let shared_with = if auto_share { lib.pairing.clone() } else { None };
    let entry = Entry {
        id,
        name,
        bytes,
        incoming: false,
        shared_with,
    };
    lib.files.push(entry.clone());
    if let Err(e) = persist_library(&app.directory, &lib.files) {
        lib.files.pop();
        let _ = std::fs::remove_file(&dest);
        return Err(e.to_string());
    }
    Ok(entry)
}
