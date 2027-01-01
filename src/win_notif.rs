#[derive(Clone, Debug)]
pub struct PcToastItem {
    pub badge: String,
    pub sender: String,
    pub body: String,
    pub silent_only: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PcNotifAccess {
    Allowed,
    Denied,
    Unavailable,
}

#[cfg(windows)]
mod imp {
    use super::{PcNotifAccess, PcToastItem};
    use std::collections::VecDeque;
    use std::sync::mpsc::{self, SyncSender};
    use std::sync::OnceLock;
    use windows::UI::Notifications::Management::{
        UserNotificationListener, UserNotificationListenerAccessStatus,
    };
    use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

    type PollReply = Box<dyn FnOnce(PcNotifAccess, Vec<PcToastItem>) + Send>;

    fn now_win_utc_ticks() -> i64 {
        let mut ft = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        unsafe { GetSystemTimeAsFileTime(&mut ft) };
        (((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)) as i64
    }

    struct NotifWorker {
        listener: Option<UserNotificationListener>,
        seeded: bool,
        active_ids: Vec<u32>,
        recent_ids: VecDeque<u32>,
        last_boundary_ids: Option<(u32, u32, u32)>,
        access_requested: bool,
    }

    impl NotifWorker {
        fn new() -> Self {
            Self {
                listener: None,
                seeded: false,
                active_ids: Vec::new(),
                recent_ids: VecDeque::with_capacity(256),
                last_boundary_ids: None,
                access_requested: false,
            }
        }

        fn remember_recent(&mut self, id: u32) {
            if !self.recent_ids.contains(&id) {
                if self.recent_ids.len() >= 256 {
                    self.recent_ids.pop_front();
                }
                self.recent_ids.push_back(id);
            }
        }

        fn badge_for_label(label: &str) -> String {
            let low = label.to_ascii_lowercase();
            if low.contains("discord") {
                return "DC".into();
            }
            if low.contains("whatsapp") {
                return "WA".into();
            }
            if low.contains("telegram") {
                return "TG".into();
            }
            if low.contains("slack") {
                return "SL".into();
            }
            if low.contains("teams") {
                return "TM".into();
            }
            if low.contains("outlook") || low.contains("mail") {
                return "ML".into();
            }
            if low.contains("chrome") || low.contains("edge") || low.contains("brave") || low.contains("firefox") {
                return "WB".into();
            }
            if low.contains("steam") {
                return "ST".into();
            }
            let mut initials = String::new();
            for word in label.split_whitespace() {
                if let Some(ch) = word.chars().find(|c| c.is_alphanumeric()) {
                    if !ch.is_ascii() {
                        return ch.to_string();
                    }
                    initials.push(ch.to_ascii_uppercase());
                    if initials.len() >= 2 {
                        break;
                    }
                }
            }
            if initials.is_empty() {
                let fallback: String = label
                    .chars()
                    .filter(|c| c.is_alphanumeric())
                    .take(2)
                    .map(|c| c.to_ascii_uppercase())
                    .collect();
                if fallback.is_empty() { "PC".into() } else { fallback }
            } else {
                initials
            }
        }

        fn poll(&mut self) -> (PcNotifAccess, Vec<PcToastItem>) {
            if self.listener.is_none() {
                match UserNotificationListener::Current() {
                    Ok(l) => self.listener = Some(l),
                    Err(_) => return (PcNotifAccess::Unavailable, Vec::new()),
                }
            }
            let Some(ref listener) = self.listener else {
                return (PcNotifAccess::Unavailable, Vec::new());
            };

            let mut status = listener
                .GetAccessStatus()
                .unwrap_or(UserNotificationListenerAccessStatus::Unspecified);
            if status == UserNotificationListenerAccessStatus::Unspecified && !self.access_requested {
                self.access_requested = true;
                if let Ok(op) = listener.RequestAccessAsync() {
                    if let Ok(s) = op.get() {
                        status = s;
                    }
                }
            }

            match status {
                UserNotificationListenerAccessStatus::Allowed => {}
                UserNotificationListenerAccessStatus::Denied => {
                    return (PcNotifAccess::Denied, Vec::new());
                }
                _ => return (PcNotifAccess::Unavailable, Vec::new()),
            }

            let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast) else {
                return (PcNotifAccess::Allowed, Vec::new());
            };
            let Ok(list) = op.get() else {
                return (PcNotifAccess::Allowed, Vec::new());
            };
            let count = list.Size().unwrap_or(0);

            if self.seeded {
                if count == 0 {
                    self.active_ids.clear();
                    self.last_boundary_ids = Some((0, 0, 0));
                    return (PcNotifAccess::Allowed, Vec::new());
                }
                if let (Ok(first_id), Ok(last_id)) = (
                    list.GetAt(0).and_then(|n| n.Id()),
                    list.GetAt(count - 1).and_then(|n| n.Id()),
                ) {
                    let boundary = (count, first_id, last_id);
                    if self.last_boundary_ids == Some(boundary) {
                        return (PcNotifAccess::Allowed, Vec::new());
                    }
                }
            }

            let mut current_ids: Vec<u32> = Vec::with_capacity(count as usize);
            let mut first_id = 0u32;
            let mut last_id = 0u32;
            for i in 0..count {
                if let Ok(item) = list.GetAt(i) {
                    if let Ok(id) = item.Id() {
                        if i == 0 {
                            first_id = id;
                        }
                        last_id = id;
                        current_ids.push(id);
                    }
                }
            }
            let mut sorted_current = current_ids.clone();
            sorted_current.sort_unstable();
            sorted_current.dedup();
            self.last_boundary_ids = Some((count, first_id, last_id));

            // First pass after launch: record all existing Action Center IDs silently
            if !self.seeded {
                for &id in sorted_current.iter().rev().take(128) {
                    self.remember_recent(id);
                }
                self.active_ids = sorted_current;
                self.seeded = true;
                return (PcNotifAccess::Allowed, Vec::new());
            }

            // Detect WpnUserService restart / Action Center DB ID counter reset
            let prev_max = self.active_ids.last().copied().unwrap_or(0);
            let cur_max = sorted_current.last().copied().unwrap_or(0);
            let overlap = sorted_current
                .iter()
                .any(|id| self.active_ids.binary_search(id).is_ok());
            if prev_max > 64 && !sorted_current.is_empty() && !overlap && cur_max < prev_max / 2 {
                self.recent_ids.clear();
            }

            let generic_key = KnownNotificationBindings::ToastGeneric().ok();
            let now_ticks = now_win_utc_ticks();
            let mut fresh: Vec<PcToastItem> = Vec::new();

            for i in 0..count {
                let Ok(item) = list.GetAt(i) else { continue };
                let Ok(id) = item.Id() else { continue };
                if self.active_ids.binary_search(&id).is_ok() || self.recent_ids.contains(&id) {
                    continue;
                }
                self.remember_recent(id);

                let silent_only = item
                    .CreationTime()
                    .ok()
                    .map(|dt| now_ticks.saturating_sub(dt.UniversalTime) > 20 * 10_000_000)
                    .unwrap_or(false);

                let app_name = item
                    .AppInfo()
                    .ok()
                    .and_then(|ai| {
                        ai.DisplayInfo()
                            .and_then(|di| di.DisplayName())
                            .ok()
                            .map(|h| h.to_string())
                            .filter(|s| !s.trim().is_empty())
                            .or_else(|| {
                                ai.AppUserModelId()
                                    .ok()
                                    .map(|h| crate::win_media::clean_app_name(&h.to_string()))
                                    .filter(|s| !s.trim().is_empty())
                            })
                    })
                    .unwrap_or_default();
                let app_trim = app_name.trim();
                if app_trim.eq_ignore_ascii_case("Luna Land")
                    || app_trim.eq_ignore_ascii_case("Lunare Dynamic Island")
                {
                    continue;
                }

                let mut lines: Vec<String> = Vec::new();
                if let Ok(notif) = item.Notification() {
                    if let Ok(vis) = notif.Visual() {
                        let binding = generic_key
                            .as_ref()
                            .and_then(|k| vis.GetBinding(k).ok())
                            .or_else(|| vis.Bindings().ok().and_then(|b| b.GetAt(0).ok()));
                        if let Some(binding) = binding {
                            if let Ok(elems) = binding.GetTextElements() {
                                let n = elems.Size().unwrap_or(0).min(4);
                                for ti in 0..n {
                                    if let Ok(el) = elems.GetAt(ti) {
                                        if let Ok(t) = el.Text() {
                                            let s = t.to_string();
                                            let clean = s.split_whitespace().collect::<Vec<_>>().join(" ");
                                            if !clean.is_empty() {
                                                lines.push(clean);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if lines.is_empty() {
                    continue;
                }
                if lines.first().is_some_and(|l| {
                    l.eq_ignore_ascii_case("Luna Land")
                        || l.eq_ignore_ascii_case("Lunare Dynamic Island")
                }) {
                    continue;
                }

                let (sender, body) = if lines.len() >= 2 {
                    let first = &lines[0];
                    let sender = if !app_trim.is_empty()
                        && !first.to_ascii_lowercase().contains(&app_trim.to_ascii_lowercase())
                    {
                        format!("{app_trim} · {first}")
                    } else if !first.is_empty() {
                        first.clone()
                    } else {
                        app_trim.to_string()
                    };
                    let body = lines[1..].join(" · ");
                    (sender, body)
                } else {
                    let sender = if app_trim.is_empty() {
                        "Windows".to_string()
                    } else {
                        app_trim.to_string()
                    };
                    (sender, lines.remove(0))
                };

                let badge_src = if !app_trim.is_empty() { app_trim } else { sender.as_str() };
                let badge = Self::badge_for_label(badge_src);

                if !body.trim().is_empty() {
                    fresh.push(PcToastItem {
                        badge,
                        sender,
                        body,
                        silent_only,
                    });
                }
            }

            self.active_ids = sorted_current;
            if fresh.len() > 3 {
                let skip = fresh.len() - 3;
                fresh.drain(0..skip);
            }
            (PcNotifAccess::Allowed, fresh)
        }
    }

    static WORKER_TX: OnceLock<SyncSender<PollReply>> = OnceLock::new();

    fn worker_sender() -> &'static SyncSender<PollReply> {
        WORKER_TX.get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<PollReply>(2);
            let _ = std::thread::Builder::new()
                .name("ll-notif".into())
                .stack_size(256 * 1024)
                .spawn(move || {
                    unsafe {
                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    }
                    let mut worker = NotifWorker::new();
                    while let Ok(reply) = rx.recv() {
                        let (access, items) = worker.poll();
                        reply(access, items);
                    }
                });
            tx
        })
    }

    pub fn request_pc_notifications<F>(reply: F) -> bool
    where
        F: FnOnce(PcNotifAccess, Vec<PcToastItem>) + Send + 'static,
    {
        worker_sender().try_send(Box::new(reply)).is_ok()
    }
}

#[cfg(windows)]
pub use imp::request_pc_notifications;

#[cfg(not(windows))]
pub fn request_pc_notifications<F>(_reply: F) -> bool
where
    F: FnOnce(PcNotifAccess, Vec<PcToastItem>) + Send + 'static,
{
    false
}
