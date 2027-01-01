#[derive(Clone, Debug)]
pub struct DirectApInfo {
    pub ssid: String,
    pub password: String,
    pub ip: String,
}

impl DirectApInfo {
    pub fn wifi_qr_payload(&self) -> String {
        let esc = |s: &str| {
            s.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace(';', "\\;")
                .replace(',', "\\,")
                .replace(':', "\\:")
        };
        format!("WIFI:T:WPA;S:{};P:{};;", esc(&self.ssid), esc(&self.password))
    }
}

#[cfg(windows)]
mod imp {
    use super::DirectApInfo;
    use std::collections::HashSet;
    use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};
    use uuid::Uuid;
    use windows::Devices::WiFiDirect::{
        WiFiDirectAdvertisementListenStateDiscoverability, WiFiDirectAdvertisementPublisher,
        WiFiDirectAdvertisementPublisherStatus,
        WiFiDirectAdvertisementPublisherStatusChangedEventArgs, WiFiDirectConnectionListener,
        WiFiDirectDevice, WiFiDirectError,
    };
    use windows::Foundation::TypedEventHandler;
    use windows::Security::Credentials::PasswordCredential;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    use windows::core::HSTRING;

    pub struct DirectApHandle {
        stop_tx: Mutex<Option<mpsc::Sender<()>>>,
        done_rx: Mutex<Option<mpsc::Receiver<()>>>,
        pub info: DirectApInfo,
    }

    impl DirectApHandle {
        pub fn start(saved_creds: Option<(String, String)>) -> Result<Self, String> {
            let (ready_tx, ready_rx) = mpsc::channel::<Result<DirectApInfo, String>>();
            let (stop_tx, stop_rx) = mpsc::channel::<()>();
            let (done_tx, done_rx) = mpsc::channel::<()>();

            std::thread::spawn(move || {
                let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };

                let attempt = start_publisher(true, saved_creds.as_ref()).or_else(|e1| {
                    if should_abort_without_retry(&e1) {
                        Err(e1)
                    } else {
                        start_publisher(false, None)
                    }
                });

                match attempt {
                    Ok((publisher, listener, devices, info)) => {
                        let gw_ip: Ipv4Addr = info.ip.parse().unwrap_or(Ipv4Addr::new(192, 168, 137, 1));
                        let dhcp_stop = Arc::new(AtomicBool::new(false));
                        let dhcp_stop_bg = dhcp_stop.clone();
                        let dhcp_handle = std::thread::spawn(move || run_micro_dhcp(gw_ip, dhcp_stop_bg));
                        let _ = ready_tx.send(Ok(info));
                        let _ = stop_rx.recv();
                        dhcp_stop.store(true, Ordering::SeqCst);
                        let _ = publisher.Stop();
                        if let Ok(mut devs) = devices.lock() {
                            for d in devs.drain(..) {
                                let _ = d.Close();
                            }
                        }
                        drop(devices);
                        drop(listener);
                        drop(publisher);
                        let _ = dhcp_handle.join();
                    }
                    Err(err) => {
                        let _ = ready_tx.send(Err(err));
                    }
                }

                if com_ok {
                    unsafe {
                        CoUninitialize();
                    }
                }
                let _ = done_tx.send(());
            });

            let info = ready_rx
                .recv_timeout(Duration::from_secs(12))
                .map_err(|_| "Wi-Fi Direct timeout.".to_string())??;

            Ok(Self {
                stop_tx: Mutex::new(Some(stop_tx)),
                done_rx: Mutex::new(Some(done_rx)),
                info,
            })
        }

        pub fn stop(&self) {
            if let Some(tx) = self.stop_tx.lock().unwrap().take() {
                let _ = tx.send(());
            }
            if let Some(rx) = self.done_rx.lock().unwrap().take() {
                let _ = rx.recv_timeout(Duration::from_secs(3));
            }
        }
    }

    impl Drop for DirectApHandle {
        fn drop(&mut self) {
            self.stop();
        }
    }

    type ActiveAp = (
        WiFiDirectAdvertisementPublisher,
        Option<WiFiDirectConnectionListener>,
        Arc<Mutex<Vec<WiFiDirectDevice>>>,
        DirectApInfo,
    );

    fn start_publisher(use_custom_ssid: bool, saved_creds: Option<&(String, String)>) -> Result<ActiveAp, String> {
        let devices: Arc<Mutex<Vec<WiFiDirectDevice>>> = Arc::new(Mutex::new(Vec::new()));

        let listener = WiFiDirectConnectionListener::new().ok();
        if let Some(ref l) = listener {
            let devs = devices.clone();
            let req_handler = TypedEventHandler::new(
                move |_, args: &Option<windows::Devices::WiFiDirect::WiFiDirectConnectionRequestedEventArgs>| {
                    if let Some(ev) = args.as_ref() {
                        if let Ok(req) = ev.GetConnectionRequest() {
                            if let Ok(info) = req.DeviceInformation() {
                                if let Ok(id) = info.Id() {
                                    if let Ok(op) = WiFiDirectDevice::FromIdAsync(&id) {
                                        if let Ok(dev) = op.get() {
                                            devs.lock().unwrap().push(dev);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Ok(())
                },
            );
            let _ = l.ConnectionRequested(&req_handler);
        }

        let publisher = WiFiDirectAdvertisementPublisher::new()
            .map_err(|e| format!("Wi-Fi Direct tidak tersedia: {e}"))?;
        let adv = publisher
            .Advertisement()
            .map_err(|e| format!("Advertisement error: {e}"))?;
        adv.SetIsAutonomousGroupOwnerEnabled(true)
            .map_err(|e| format!("Autonomous GO error: {e}"))?;
        let _ = adv.SetListenStateDiscoverability(
            WiFiDirectAdvertisementListenStateDiscoverability::Normal,
        );
        let legacy = adv
            .LegacySettings()
            .map_err(|e| format!("LegacySettings error: {e}"))?;
        legacy
            .SetIsEnabled(true)
            .map_err(|e| format!("Enable Legacy AP error: {e}"))?;

        let mut custom_ssid = String::new();
        let mut custom_pass = String::new();
        if use_custom_ssid {
            if let Some((ssid, pass)) = saved_creds {
                custom_ssid = ssid.clone();
                custom_pass = pass.clone();
            } else {
                let tag = &Uuid::new_v4().simple().to_string()[..4].to_uppercase();
                custom_ssid = format!("DIRECT-LL-LunaLand-{tag}");
                let pass_raw = Uuid::new_v4().simple().to_string();
                custom_pass = format!("Luna{}", &pass_raw[..6]);
            }
            let _ = legacy.SetSsid(&HSTRING::from(&custom_ssid));
            if let Ok(cred) = PasswordCredential::new() {
                if cred.SetPassword(&HSTRING::from(&custom_pass)).is_ok() {
                    let _ = legacy.SetPassphrase(&cred);
                }
            }
        }

        let last_err: Arc<Mutex<Option<WiFiDirectError>>> = Arc::new(Mutex::new(None));
        let err_cb = last_err.clone();
        let handler = TypedEventHandler::<
            WiFiDirectAdvertisementPublisher,
            WiFiDirectAdvertisementPublisherStatusChangedEventArgs,
        >::new(move |_, args| {
            if let Some(a) = args.as_ref() {
                if let Ok(e) = a.Error() {
                    *err_cb.lock().unwrap() = Some(e);
                }
            }
            Ok(())
        });
        let _ = publisher.StatusChanged(&handler);

        let pre_ips: HashSet<Ipv4Addr> = current_ipv4s().into_iter().collect();

        publisher
            .Start()
            .map_err(|e| format!("Gagal menyalakan Wi-Fi Direct: {e}"))?;

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut started = false;
        let mut detected_ip: Option<Ipv4Addr> = None;

        while Instant::now() < deadline {
            if let Ok(status) = publisher.Status() {
                if status == WiFiDirectAdvertisementPublisherStatus::Started {
                    started = true;
                    detected_ip = pick_wfd_gateway_ip(&current_ipv4s(), &pre_ips);
                    if detected_ip.is_some() {
                        break;
                    }
                } else if status == WiFiDirectAdvertisementPublisherStatus::Aborted {
                    let code = *last_err.lock().unwrap();
                    let _ = publisher.Stop();
                    return Err(match code {
                        Some(WiFiDirectError::RadioNotAvailable) => {
                            "Wi-Fi laptop mati! Nyalakan tombol Wi-Fi dulu (tanpa internet/router tetap bisa).".into()
                        }
                        Some(WiFiDirectError::ResourceInUse) => {
                            "Wi-Fi Direct sedang dipakai (matikan Mobile Hotspot Windows dulu).".into()
                        }
                        _ => "Wi-Fi Direct dibatalkan driver — pastikan tombol Wi-Fi laptop menyala.".into(),
                    });
                }
            }
            std::thread::sleep(Duration::from_millis(120));
        }

        if !started {
            let _ = publisher.Stop();
            return Err("Wi-Fi Direct timeout — pastikan tombol Wi-Fi laptop menyala.".into());
        }

        let actual_ssid = legacy
            .Ssid()
            .ok()
            .map(|s| s.to_string_lossy())
            .filter(|s| !s.is_empty())
            .unwrap_or(custom_ssid);
        let actual_pass = legacy
            .Passphrase()
            .ok()
            .and_then(|c| c.Password().ok())
            .map(|s| s.to_string_lossy())
            .filter(|s| !s.is_empty())
            .unwrap_or(custom_pass);
        let ip = detected_ip
            .unwrap_or(Ipv4Addr::new(192, 168, 137, 1))
            .to_string();

        Ok((
            publisher,
            listener,
            devices,
            DirectApInfo {
                ssid: actual_ssid,
                password: actual_pass,
                ip,
            },
        ))
    }

    fn current_ipv4s() -> Vec<Ipv4Addr> {
        if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|iface| match iface.ip() {
                std::net::IpAddr::V4(ip) if !ip.is_loopback() => Some(ip),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn should_abort_without_retry(err: &str) -> bool {
        err.contains("Wi-Fi laptop")
            || err.contains("ResourceInUse")
            || err.contains("sedang dipakai")
    }

    pub(crate) fn pick_wfd_gateway_ip(now_ips: &[Ipv4Addr], pre_ips: &HashSet<Ipv4Addr>) -> Option<Ipv4Addr> {
        if let Some(&ip) = now_ips.iter().find(|ip| ip.octets() == [192, 168, 137, 1]) {
            return Some(ip);
        }
        if let Some(&ip) = now_ips.iter().find(|ip| {
            let o = ip.octets();
            o[0] == 192 && o[1] == 168 && o[2] == 137
        }) {
            return Some(ip);
        }
        if let Some(ip) = now_ips
            .iter()
            .copied()
            .find(|ip| ip.is_private() && !pre_ips.contains(ip))
        {
            return Some(ip);
        }
        now_ips
            .iter()
            .copied()
            .find(|ip| ip.is_link_local() && !pre_ips.contains(ip))
    }

    pub(crate) fn build_dhcp_reply(req: &[u8], server_ip: Ipv4Addr) -> Option<Vec<u8>> {
        if req.len() < 240 || req[0] != 1 || req[236..240] != [99, 130, 83, 99] {
            return None;
        }
        let mut msg_type: Option<u8> = None;
        let mut requested_ip: Option<Ipv4Addr> = None;
        let mut i = 240;
        while i < req.len() {
            let opt = req[i];
            if opt == 255 {
                break;
            }
            if opt == 0 {
                i += 1;
                continue;
            }
            if i + 1 >= req.len() {
                break;
            }
            let len = req[i + 1] as usize;
            if i + 2 + len > req.len() {
                break;
            }
            let val = &req[i + 2..i + 2 + len];
            if opt == 53 && len == 1 {
                msg_type = Some(val[0]);
            } else if opt == 50 && len == 4 {
                requested_ip = Some(Ipv4Addr::new(val[0], val[1], val[2], val[3]));
            }
            i += 2 + len;
        }

        let reply_type = match msg_type? {
            1 => 2u8,
            3 => 5u8,
            _ => return None,
        };

        let gw = server_ip.octets();
        let client_ip = requested_ip
            .filter(|ip| {
                let o = ip.octets();
                o[0] == gw[0] && o[1] == gw[1] && o[2] == gw[2] && o[3] >= 2 && o[3] <= 250 && o[3] != gw[3]
            })
            .unwrap_or_else(|| {
                let mut hash = 0u32;
                for &b in &req[28..34] {
                    hash = hash.wrapping_mul(31).wrapping_add(b as u32);
                }
                let mut host = 20u8 + (hash % 180) as u8;
                if host == gw[3] {
                    host = host.saturating_add(1);
                }
                Ipv4Addr::new(gw[0], gw[1], gw[2], host)
            });

        let mut resp = vec![0u8; 300];
        resp[0] = 2;
        resp[1] = req[1];
        resp[2] = req[2];
        resp[4..8].copy_from_slice(&req[4..8]);
        resp[10] = 0x80;
        resp[16..20].copy_from_slice(&client_ip.octets());
        resp[20..24].copy_from_slice(&gw);
        resp[28..44].copy_from_slice(&req[28..44]);
        resp[236..240].copy_from_slice(&[99, 130, 83, 99]);

        let opts: [u8; 22] = [
            53, 1, reply_type,
            54, 4, gw[0], gw[1], gw[2], gw[3],
            51, 4, 0, 0, 0x0e, 0x10,
            1, 4, 255, 255, 255, 0,
            255,
        ];
        resp[240..240 + opts.len()].copy_from_slice(&opts);
        Some(resp)
    }

    fn run_micro_dhcp(server_ip: Ipv4Addr, stop: Arc<AtomicBool>) {
        let mut sock = None;
        for _ in 0..40 {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            if let Ok(s) = UdpSocket::bind(SocketAddrV4::new(server_ip, 67)) {
                sock = Some(s);
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        let Some(socket) = sock else {
            return;
        };
        let _ = socket.set_broadcast(true);
        let _ = socket.set_read_timeout(Some(Duration::from_millis(250)));
        let mut buf = [0u8; 1024];
        while !stop.load(Ordering::Relaxed) {
            if let Ok((len, _src)) = socket.recv_from(&mut buf) {
                if let Some(reply) = build_dhcp_reply(&buf[..len], server_ip) {
                    let _ = socket.send_to(&reply, SocketAddrV4::new(Ipv4Addr::BROADCAST, 68));
                }
            }
        }
    }
}

#[cfg(windows)]
pub use imp::DirectApHandle;

#[cfg(not(windows))]
pub struct DirectApHandle {
    pub info: DirectApInfo,
}
#[cfg(not(windows))]
impl DirectApHandle {
    pub fn start(_saved_creds: Option<(String, String)>) -> Result<Self, String> {
        Err("Wi-Fi Direct only supported on Windows".into())
    }
    pub fn stop(&self) {}
}

#[cfg(test)]
mod tests {
    use super::DirectApInfo;

    #[test]
    fn wifi_qr_escapes_special_chars() {
        let info = DirectApInfo {
            ssid: "DIRECT-LN-Lunare-1A2B".into(),
            password: "Lun1234567".into(),
            ip: "192.168.137.1".into(),
        };
        assert_eq!(
            info.wifi_qr_payload(),
            "WIFI:T:WPA;S:DIRECT-LN-Lunare-1A2B;P:Lun1234567;;"
        );
    }

    #[cfg(windows)]
    #[test]
    fn pick_wfd_ip_ignores_preexisting_ethernet_apipa() {
        use std::collections::HashSet;
        use std::net::Ipv4Addr;

        let pre: HashSet<Ipv4Addr> = [
            Ipv4Addr::new(192, 168, 0, 106),
            Ipv4Addr::new(169, 254, 57, 149),
            Ipv4Addr::new(169, 254, 216, 23),
        ]
        .into_iter()
        .collect();
        let before = vec![
            Ipv4Addr::new(192, 168, 0, 106),
            Ipv4Addr::new(169, 254, 57, 149),
            Ipv4Addr::new(169, 254, 216, 23),
        ];
        assert_eq!(super::imp::pick_wfd_gateway_ip(&before, &pre), None);

        let mut after = before;
        after.push(Ipv4Addr::new(192, 168, 137, 1));
        assert_eq!(
            super::imp::pick_wfd_gateway_ip(&after, &pre),
            Some(Ipv4Addr::new(192, 168, 137, 1))
        );
    }

    #[cfg(windows)]
    #[test]
    fn pick_wfd_ip_accepts_newly_assigned_apipa_and_aborts_resource_in_use() {
        use std::collections::HashSet;
        use std::net::Ipv4Addr;

        let pre: HashSet<Ipv4Addr> = [Ipv4Addr::new(192, 168, 0, 106)].into_iter().collect();
        let now = vec![
            Ipv4Addr::new(192, 168, 0, 106),
            Ipv4Addr::new(169, 254, 88, 1),
        ];
        assert_eq!(
            super::imp::pick_wfd_gateway_ip(&now, &pre),
            Some(Ipv4Addr::new(169, 254, 88, 1))
        );
        assert!(super::imp::should_abort_without_retry(
            "Wi-Fi Direct sedang dipakai (matikan Mobile Hotspot Windows dulu)."
        ));
        assert!(super::imp::should_abort_without_retry("Wi-Fi laptop mati!"));
        assert!(!super::imp::should_abort_without_retry("custom ssid rejected"));
    }

    #[cfg(windows)]
    #[test]
    fn micro_dhcp_answers_discover_and_request() {
        use std::net::Ipv4Addr;

        let gw = Ipv4Addr::new(192, 168, 137, 1);
        let mut req = vec![0u8; 260];
        req[0] = 1;
        req[1] = 1;
        req[2] = 6;
        req[4..8].copy_from_slice(&[0x12, 0x34, 0x56, 0x78]);
        req[28..34].copy_from_slice(&[0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x01]);
        req[236..240].copy_from_slice(&[99, 130, 83, 99]);
        req[240..244].copy_from_slice(&[53, 1, 1, 255]);

        let offer = super::imp::build_dhcp_reply(&req, gw).expect("DHCPOFFER expected");
        assert_eq!(offer[0], 2);
        assert_eq!(&offer[4..8], &[0x12, 0x34, 0x56, 0x78]);
        assert_eq!(&offer[16..19], &[192, 168, 137]);
        assert!(offer[19] >= 20 && offer[19] <= 200);
        assert_eq!(&offer[240..243], &[53, 1, 2]);

        let offered_last = offer[19];
        req[240..250].copy_from_slice(&[53, 1, 3, 50, 4, 192, 168, 137, offered_last, 255]);
        let ack = super::imp::build_dhcp_reply(&req, gw).expect("DHCPACK expected");
        assert_eq!(ack[19], offered_last);
        assert_eq!(&ack[240..243], &[53, 1, 5]);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires physical Wi-Fi adapter"]
    fn live_wfd_soft_ap_starts_and_stops_cleanly() {
        let handle = super::DirectApHandle::start(None).expect("Wi-Fi Direct Soft-AP should start");
        assert!(!handle.info.ssid.is_empty());
        assert!(handle.info.password.len() >= 8);
        assert!(handle.info.ip.starts_with("192.168.") || handle.info.ip.starts_with("169.254."));
        handle.stop();
    }
}
