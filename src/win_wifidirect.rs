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
    use std::net::Ipv4Addr;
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
        pub info: DirectApInfo,
    }

    impl DirectApHandle {
        pub fn start(saved_creds: Option<(String, String)>) -> Result<Self, String> {
            let (ready_tx, ready_rx) = mpsc::channel::<Result<DirectApInfo, String>>();
            let (stop_tx, stop_rx) = mpsc::channel::<()>();

            std::thread::spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                }

                let attempt = start_publisher(true, saved_creds.as_ref()).or_else(|e1| {
                    if e1.contains("Wi-Fi laptop") || e1.contains("ResourceInUse") {
                        Err(e1)
                    } else {
                        start_publisher(false, None)
                    }
                });

                match attempt {
                    Ok((publisher, listener, devices, info)) => {
                        let _ = ready_tx.send(Ok(info));
                        let _ = stop_rx.recv();
                        let _ = publisher.Stop();
                        drop(devices);
                        drop(listener);
                        drop(publisher);
                    }
                    Err(err) => {
                        let _ = ready_tx.send(Err(err));
                    }
                }

                unsafe {
                    CoUninitialize();
                }
            });

            let info = ready_rx
                .recv_timeout(Duration::from_secs(12))
                .map_err(|_| "Wi-Fi Direct timeout.".to_string())??;

            Ok(Self {
                stop_tx: Mutex::new(Some(stop_tx)),
                info,
            })
        }

        pub fn stop(&self) {
            if let Some(tx) = self.stop_tx.lock().unwrap().take() {
                let _ = tx.send(());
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
        now_ips
            .iter()
            .copied()
            .find(|ip| ip.is_private() && !pre_ips.contains(ip))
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
    #[ignore = "requires physical Wi-Fi adapter"]
    fn live_wfd_soft_ap_starts_and_stops_cleanly() {
        let handle = super::DirectApHandle::start(None).expect("Wi-Fi Direct Soft-AP should start");
        assert!(!handle.info.ssid.is_empty());
        assert!(handle.info.password.len() >= 8);
        assert!(handle.info.ip.starts_with("192.168.") || handle.info.ip.starts_with("169.254."));
        handle.stop();
    }
}
