use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::state::UiConfig;
use crate::updater::UpdateCheckResult;
use crate::win_wifidirect::{DirectApHandle, DirectApInfo};

pub const PREFERRED_PHONE_PORT: u16 = 51820;

fn is_virtual_or_internal_iface(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.contains("virtualbox")
        || low.contains("vmware")
        || low.contains("vethernet")
        || low.contains("hyper-v")
        || low.contains("wsl")
        || low.contains("docker")
        || low.contains("tailscale")
        || low.contains("zerotier")
        || low.contains("hamachi")
        || low.contains("radmin")
        || low.contains("bluetooth")
        || low.contains("local area connection*")
        || low.contains("wi-fi direct")
        || low.contains("loopback")
}

pub fn rank_lan_ips(candidates: &[(String, Ipv4Addr)], default_route: Option<Ipv4Addr>) -> (Vec<Ipv4Addr>, Option<Ipv4Addr>) {
    let mut primary: Vec<Ipv4Addr> = Vec::new();
    let mut secondary: Vec<Ipv4Addr> = Vec::new();
    let mut link_local: Vec<Ipv4Addr> = Vec::new();

    for (name, ip) in candidates {
        let ip = *ip;
        if ip.is_loopback() || ip.is_unspecified() {
            continue;
        }
        if ip.octets() == [192, 168, 137, 1] {
            continue;
        }
        let is_vbox_subnet = ip.octets()[0] == 192 && ip.octets()[1] == 168 && ip.octets()[2] == 56;
        if ip.is_link_local() {
            link_local.push(ip);
        } else if ip.is_private() {
            if is_virtual_or_internal_iface(name) || is_vbox_subnet {
                secondary.push(ip);
            } else {
                primary.push(ip);
            }
        }
    }

    primary.sort_unstable();
    primary.dedup();
    secondary.sort_unstable();
    secondary.dedup();
    link_local.sort_unstable();
    link_local.dedup();

    let mut ordered: Vec<Ipv4Addr> = Vec::new();
    if let Some(def) = default_route {
        if def.is_private() && !def.is_loopback() && def.octets() != [192, 168, 137, 1] {
            ordered.push(def);
        }
    }
    for ip in primary {
        if !ordered.contains(&ip) {
            ordered.push(ip);
        }
    }
    if ordered.is_empty() {
        for ip in secondary {
            if !ordered.contains(&ip) {
                ordered.push(ip);
            }
        }
    } else {
        for ip in secondary {
            if !ordered.contains(&ip) {
                ordered.push(ip);
            }
        }
    }
    if ordered.is_empty() {
        for ip in link_local {
            if !ordered.contains(&ip) {
                ordered.push(ip);
            }
        }
    }

    let preferred = ordered.first().copied();
    (ordered, preferred)
}

pub fn detect_lan_networks() -> (Vec<Ipv4Addr>, Option<Ipv4Addr>) {
    let candidates: Vec<(String, Ipv4Addr)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|iface| match iface.ip() {
            std::net::IpAddr::V4(ip) if ip.is_private() || ip.is_link_local() => Some((iface.name, ip)),
            _ => None,
        })
        .collect();

    let default_route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|socket| {
            socket.connect(("192.0.2.1", 9))?;
            socket.local_addr()
        })
        .ok()
        .and_then(|address| match address.ip() {
            std::net::IpAddr::V4(ip) if ip.is_private() => Some(ip),
            _ => None,
        });

    rank_lan_ips(&candidates, default_route)
}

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
    pub phone_gen: AtomicU64,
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
    let my_gen = app.phone_gen.fetch_add(1, Ordering::SeqCst) + 1;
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
                    let (sd_tx, sd_rx) = oneshot::channel::<()>();
                    let serve_fut = std::future::IntoFuture::into_future(
                        axum::serve(listener, router).with_graceful_shutdown(async move {
                            let _ = sd_rx.await;
                        }),
                    );
                    tokio::pin!(serve_fut);
                    tokio::select! {
                        _ = &mut serve_fut => {}
                        _ = stop_rx => {
                            let _ = sd_tx.send(());
                            let _ = tokio::time::timeout(
                                std::time::Duration::from_millis(300),
                                serve_fut,
                            )
                            .await;
                        }
                    }
                    if app_clone.phone_gen.load(Ordering::SeqCst) == my_gen {
                        let _ = app_clone.phone_port.compare_exchange(
                            port,
                            0,
                            Ordering::SeqCst,
                            Ordering::SeqCst,
                        );
                    }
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
    drop(lib);
    if !crate::win_system::is_public_firewall_allowed() {
        let _ = crate::win_system::request_public_firewall_allow();
    }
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
    let removed = lib.notes.len() != before;
    if removed {
        let _ = persist_notes(&app.directory, &lib.notes);
    }
    removed
}

pub fn clear_all_notes(app: &App) {
    let mut lib = app.library.lock().unwrap();
    lib.notes.clear();
    let _ = persist_notes(&app.directory, &lib.notes);
}

fn atomic_write_json(directory: &Path, filename: &str, data: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(directory)?;
    let tmp = directory.join(format!("{filename}.{}.tmp", Uuid::new_v4().simple()));
    std::fs::write(&tmp, data)?;
    let dst = directory.join(filename);
    let mut last_err = None;
    for _ in 0..4 {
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

pub fn persist_notes(directory: &Path, notes: &[Note]) -> std::io::Result<()> {
    let data = serde_json::to_vec(notes).map_err(std::io::Error::other)?;
    atomic_write_json(directory, "notes.json", &data)
}

pub fn persist_library(directory: &Path, files: &[Entry]) -> std::io::Result<()> {
    let data = serde_json::to_vec(files).map_err(std::io::Error::other)?;
    atomic_write_json(directory, "library.json", &data)
}

fn is_windows_reserved_stem(stem: &str) -> bool {
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    )
}

fn sanitize_stash_filename(name: &str) -> String {
    let trimmed = name.trim();
    let mut out = String::with_capacity(trimmed.len().min(180));
    for ch in trimmed.chars().take(180) {
        if matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || ch.is_control() {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let clean = out.trim_matches([' ', '.']);
    if clean.is_empty() {
        return "file.bin".to_string();
    }
    let stem = clean.split('.').next().unwrap_or(clean);
    if is_windows_reserved_stem(stem) {
        format!("_{clean}")
    } else {
        clean.to_string()
    }
}

pub fn materialize_named_file(directory: &Path, id: &str, name: &str) -> std::io::Result<PathBuf> {
    let src = directory.join("files").join(id);
    if !src.is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "Stored file missing"));
    }
    let stash_dir = directory.join("stash").join(id);
    std::fs::create_dir_all(&stash_dir)?;
    let dst = stash_dir.join(sanitize_stash_filename(name));
    if dst.is_file() {
        let same_len = std::fs::metadata(&src).ok().map(|m| m.len())
            == std::fs::metadata(&dst).ok().map(|m| m.len());
        if same_len {
            return Ok(dst);
        }
        let _ = std::fs::remove_file(&dst);
    }
    if std::fs::hard_link(&src, &dst).is_err() {
        std::fs::copy(&src, &dst)?;
    }
    Ok(dst)
}

pub fn remove_stored_file(directory: &Path, id: &str) {
    let _ = std::fs::remove_file(directory.join("files").join(id));
    let _ = std::fs::remove_dir_all(directory.join("stash").join(id));
}

pub const MAX_LOCAL_FILE_BYTES: u64 = 4 * 1024 * 1024 * 1024;

pub fn add_local_file(app: &App, src_path: &Path, auto_share: bool) -> Result<Entry, String> {
    let meta = std::fs::metadata(src_path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("Source path is not a regular file".to_string());
    }
    if meta.len() > MAX_LOCAL_FILE_BYTES {
        return Err("File exceeds 4 GB transfer limit".to_string());
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_lan_ips_prefers_wifi_over_virtualbox_and_apipa() {
        let candidates = vec![
            ("Ethernet 2".into(), Ipv4Addr::new(192, 168, 56, 1)),
            ("Local Area Connection* 10".into(), Ipv4Addr::new(169, 254, 179, 20)),
            ("Ethernet".into(), Ipv4Addr::new(169, 254, 57, 149)),
            ("Wi-Fi 2".into(), Ipv4Addr::new(192, 168, 0, 106)),
            ("Local Area Connection* 10".into(), Ipv4Addr::new(192, 168, 137, 1)),
        ];
        let (ordered, preferred) = rank_lan_ips(&candidates, Some(Ipv4Addr::new(192, 168, 0, 106)));
        assert_eq!(preferred, Some(Ipv4Addr::new(192, 168, 0, 106)));
        assert_eq!(ordered[0], Ipv4Addr::new(192, 168, 0, 106));
        assert!(!ordered.contains(&Ipv4Addr::new(169, 254, 57, 149)));
        assert!(!ordered.contains(&Ipv4Addr::new(192, 168, 137, 1)));
    }

    #[test]
    fn materialize_named_file_creates_named_copy_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!("lunaland_stash_{}", Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("files")).unwrap();
        let id = Uuid::new_v4().to_string();
        std::fs::write(dir.join("files").join(&id), b"hello-luna-stash").unwrap();
        let path = materialize_named_file(&dir, &id, "Report:Final?.txt").unwrap();
        assert_eq!(path.file_name().unwrap().to_string_lossy(), "Report_Final_.txt");
        assert_eq!(std::fs::read(&path).unwrap(), b"hello-luna-stash");
        remove_stored_file(&dir, &id);
        assert!(!path.exists());
        assert!(!dir.join("files").join(&id).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
