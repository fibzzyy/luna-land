#[cfg(windows)]
mod imp {
    use crate::APP_VERSION;
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    use qrcode::QrCode;
    use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
        CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC,
        HBITMAP, HDC, ReleaseDC, SelectObject,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Power::{
        HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification,
        UnregisterPowerSettingNotification,
    };
    use windows_sys::Win32::System::SystemServices::GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS;
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
    };
    use windows_sys::Win32::UI::Accessibility::{
        HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent,
    };
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, MOD_ALT, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, ReleaseCapture, SetCapture,
        SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, UnregisterHotKey,
    };
    use windows_sys::Win32::UI::Shell::{
        DragAcceptFiles, DragFinish, DragQueryFileW, HDROP, NIF_ICON, NIF_MESSAGE, NIF_TIP,
        NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CS_DBLCLKS, CallNextHookEx, CreatePopupMenu, CreateWindowExW,
        DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW,
        EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND, FindWindowW,
        GWL_EXSTYLE, GWLP_USERDATA, GetCursorPos, GetForegroundWindow, GetMessageW,
        GetWindowLongPtrW, GetWindowLongW, GetWindowRect, HHOOK, HWND_TOPMOST, IDC_ARROW, IDC_HAND,
        IsWindowVisible, KBDLLHOOKSTRUCT,
        KillTimer, LoadCursorW, LoadIconW, MF_CHECKED, MF_SEPARATOR, MF_STRING, MSG,
        PBT_APMPOWERSTATUSCHANGE, PBT_POWERSETTINGCHANGE, PostMessageW, PostQuitMessage,
        RegisterClassExW, RegisterWindowMessageW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetCursor, SetForegroundWindow,
        SetTimer, SetWindowLongPtrW, SetWindowLongW, SetWindowPos, SetWindowsHookExW, ShowWindow,
        TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
        TranslateMessage, ULW_ALPHA, UnhookWindowsHookEx, UpdateLayeredWindow, WH_KEYBOARD_LL,
        WINDOWPOS, WINEVENT_OUTOFCONTEXT, WM_ACTIVATE, WM_APP, WM_CHAR, WM_DESTROY,
        WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_HOTKEY, WM_KEYDOWN, WM_KEYUP,
        WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
        WM_MOUSEWHEEL, WM_POWERBROADCAST, WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE,
        WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };
    use windows_sys::w;

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmFlush() -> i32;
    }

    use crate::agent_bridge::{
        AgentCommand, AgentStatusActivity, AgentStatusMedia, AgentStatusSnapshot, AgentStatusTimer,
        drain_queue, mcp_config_snippet, write_status_snapshot,
    };
    use crate::island_ui::{
        ACTIVE_W, Action, AgentActivity, CanvasMode, DownloadView, HitTarget, HudKind,
        IslandRenderer, IslandViewModel, LYRIC_PILL_TR_H, MINI_ACTIVE_H, MINI_ACTIVE_W,
        PingStatus, ShelfFileView, ShelfNoteView, Tab, TextFieldId, ToastState, UpdateBannerState,
        UpdateStatus, VoiceUiState, decode_album_cover,
    };
    use crate::shared::{
        Note, Shared, add_local_file, materialize_named_file, persist_library, persist_notes,
        remove_stored_file,
    };
    use crate::state::{
        LyricSyncStore, UiConfig, format_idle_clock_label, is_active_download_file, now_unix_epoch,
        parse_lrc,
    };
    use crate::updater::{
        LyricCandidate, UpdateCheckResult, check_latest_release, download_and_install_update,
        fetch_auto_lyrics_candidates, translate_lrc_lines,
    };
    use crate::win_audio;
    use crate::win_media::{MediaClock, MediaSnapshot, request_media_poll, set_media_wakeup};
    use crate::win_system::{
        CpuSampler, MonitorRect, battery_status, capture_fullscreen_png, clipboard_get_text,
        clipboard_set_files, clipboard_set_text, enumerate_monitors, extract_otp,
        is_fullscreen_app_active, is_top_edge_covered, local_time, lock_workstation,
        memory_metrics, monitor_dpi_scale, pick_open_files, pick_save_file, ping_host,
        query_privacy_usage, resolve_target_monitor, restart_system, sample_system_stats,
        send_ctrl_v, send_snip_hotkey, send_vk, set_autostart_enabled, shell_open,
        shutdown_system, sleep_system, start_file_drag_out, suppress_legacy_osd_window,
        suppress_osd_hwnd, sync_autostart_entry, trim_working_set, wide,
    };
    use crate::win_voice::{
        VoiceRecorder, has_speech_energy, install_local_ai, is_local_ai_ready,
        transcribe_wav_local, write_pcm16_mono_wav,
    };

    const TIMER_SECOND: usize = 2;
    const TIMER_COLLAPSE: usize = 3;
    const TIMER_TRIM: usize = 4;
    const TIMER_HOVER_EXPAND: usize = 5;
    const TIMER_PEEK: usize = 6;
    const TIMER_SINGLE_CLICK: usize = 7;
    const TIMER_TOUR_START: usize = 8;
    const TIMER_AUTO_UPDATE: usize = 9;
    const WM_MOUSELEAVE: u32 = 0x02A3;
    const WM_TRAY: u32 = WM_APP + 10;
    const WM_BG_EVENT: u32 = WM_APP + 11;
    const WM_OPEN_APP: u32 = WM_APP + 12;
    const WM_TOGGLE_ISLAND: u32 = WM_APP + 13;
    const WM_VSYNC_TICK: u32 = WM_APP + 14;
    const WM_HUD_KEY: u32 = WM_APP + 15;
    const WM_AGENT_IPC: u32 = WM_APP + 16;
    const WM_OSD_INTERCEPTED: u32 = WM_APP + 17;
    const WM_FOREGROUND_CHANGED: u32 = WM_APP + 18;
    const WM_MEDIA_CHANGED: u32 = WM_APP + 19;
    const WM_QUIT_ALL: u32 = WM_APP + 20;

    const LLKHF_INJECTED: u32 = 0x0000_0010;

    const HOTKEY_VOICE: i32 = 1;
    const HOTKEY_AI: i32 = 2;
    const PBT_APMRESUMESUSPEND: u32 = 0x0007;
    const PBT_APMRESUMEAUTOMATIC: u32 = 0x0012;

    const MA_NOACTIVATE: isize = 3;
    const MA_ACTIVATE: isize = 1;

    static HOOK_TARGET_HWND: AtomicUsize = AtomicUsize::new(0);
    static HOOK_HUD_ENABLED: AtomicBool = AtomicBool::new(true);
    static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);

    unsafe extern "system" fn low_level_kbd_proc(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if code == 0 && HOOK_HUD_ENABLED.load(Ordering::Relaxed) {
            let kb = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
            // Ignore synthetic key events (e.g. our own send_vk fallback) to prevent infinite feedback loops.
            if (kb.flags & LLKHF_INJECTED) == 0 && matches!(kb.vkCode, 0xAD | 0xAE | 0xAF) {
                let target = HOOK_TARGET_HWND.load(Ordering::Relaxed) as HWND;
                if !target.is_null() {
                    let msg = wparam as u32;
                    if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
                        unsafe { PostMessageW(target, WM_HUD_KEY, kb.vkCode as WPARAM, 0) };
                        return 1;
                    } else if msg == WM_KEYUP || msg == WM_SYSKEYUP {
                        return 1;
                    }
                }
            }
        }
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }

    unsafe extern "system" fn osd_win_event_proc(
        _hook: HWINEVENTHOOK,
        _event: u32,
        hwnd: HWND,
        id_object: i32,
        id_child: i32,
        _thread: u32,
        _time: u32,
    ) {
        if id_object == 0 && id_child == 0 && HOOK_HUD_ENABLED.load(Ordering::Relaxed) {
            if suppress_osd_hwnd(hwnd) {
                let target = HOOK_TARGET_HWND.load(Ordering::Relaxed) as HWND;
                if !target.is_null() {
                    unsafe { PostMessageW(target, WM_OSD_INTERCEPTED, 0, 0) };
                }
            }
        }
    }

    unsafe extern "system" fn fg_win_event_proc(
        _hook: HWINEVENTHOOK,
        _event: u32,
        _hwnd: HWND,
        _id_object: i32,
        _id_child: i32,
        _thread: u32,
        _time: u32,
    ) {
        let target = HOOK_TARGET_HWND.load(Ordering::Relaxed) as HWND;
        if !target.is_null() {
            unsafe { PostMessageW(target, WM_FOREGROUND_CHANGED, 0, 0) };
        }
    }

    enum BgEvent {
        Media(MediaSnapshot),
        Lyrics(String, Vec<LyricCandidate>, f64),
        LyricTranslations(String, usize, Vec<String>),
        UpdateChecked(Result<UpdateCheckResult, String>),
        AutoUpdateChecked(Result<UpdateCheckResult, String>),
        UpdateProgress(u8),
        UpdateFinished(Result<String, String>),
        DirectApReady(Result<crate::win_wifidirect::DirectApInfo, String>),
        PingDone(Result<u32, String>),
        VoiceInstallProgress(u8, String),
        VoiceInstallDone(Result<(), String>),
        VoiceTranscribed(Result<String, String>),
        ConvertDone(Result<crate::file_tools::ConvertResult, String>),
        AiDone(u64, Result<String, String>),
        PcNotifications(crate::win_notif::PcNotifAccess, Vec<crate::win_notif::PcToastItem>),
    }

    struct Host {
        hwnd: HWND,
        app: Shared,
        vm: IslandViewModel,
        renderer: IslandRenderer,
        hits: Vec<HitTarget>,
        dpi_scale: f32,
        tracking_mouse: bool,
        anim_running: bool,
        hidden_for_fullscreen: bool,
        dialog_open: bool,

        vsync_ctrl: Arc<(Mutex<bool>, Condvar)>,
        vsync_pending: Arc<AtomicBool>,
        vsync_stop: Arc<AtomicBool>,
        last_hovered_hit: Option<usize>,
        last_eq_paint: Instant,

        vel_w: f32,
        vel_h: f32,
        vel_r: f32,
        vel_y: f32,
        last_anim: Instant,

        dib_dc: HDC,
        dib_bmp: HBITMAP,
        dib_bits: *mut u8,
        dib_w: i32,
        dib_h: i32,
        last_canvas_mode: CanvasMode,
        keep_full_canvas: bool,
        trim_scheduled: bool,
        last_trim: Instant,
        keyboard_active: bool,
        last_lyric_track: String,
        lyric_sync_store: LyricSyncStore,
        lyric_fetched_duration: f64,
        auto_update_retry_count: u8,
        notified_update_version: String,

        toast_until: Option<Instant>,
        hud_until: Option<Instant>,
        notice_until: Option<Instant>,
        power_confirm_until: Option<Instant>,
        media_clock: MediaClock,
        media_poll_queued: bool,
        last_thumb_sig: u64,

        cpu_sampler: CpuSampler,
        prev_charging: Option<bool>,
        last_brightness: Option<u8>,
        last_volume: Option<(u8, bool)>,
        kbd_hook: HHOOK,
        osd_show_hook: HWINEVENTHOOK,
        osd_loc_hook: HWINEVENTHOOK,
        fg_hook: HWINEVENTHOOK,
        bright_notify: HPOWERNOTIFY,

        bg_tx: Sender<BgEvent>,
        bg_rx: Receiver<BgEvent>,
        media_poll_busy: bool,
        poll_tick: u32,
        known_incoming_files: usize,
        known_incoming_note_id: Option<String>,
        prev_dl_sizes: HashMap<String, u64>,
        prev_dl_time: Instant,
        active_dl_names: Vec<String>,
        latest_release: Option<UpdateCheckResult>,
        pending_update_banner: Option<UpdateBannerState>,
        tray_added: bool,
        mini_override: Option<bool>,
        ignore_next_lbuttonup: bool,
        expanded_at: Instant,
        last_click: Option<(Instant, i32, i32)>,
        pending_file_drag: Option<(String, String, f32, f32)>,
        scrub_drag: Option<(f32, f32)>,
        target_monitor: MonitorRect,
        last_audio_device_id: Option<String>,
        voice_recorder: Option<VoiceRecorder>,
        voice_started_at: Option<Instant>,
        voice_hotkey_registered: bool,
        ai_hotkey_registered: bool,
        ai_req_seq: u64,
        lyric_refetch_count: u8,
        open_grace_until: Option<Instant>,
        notif_poll_busy: bool,
    }

    pub fn notify_agent_ipc() {
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), w!("Luna Land · Island"));
            if !hwnd.is_null() {
                PostMessageW(hwnd, WM_AGENT_IPC, 0, 0);
            }
        }
    }

    pub fn toggle_island_from_app() {
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), w!("Luna Land · Island"));
            if !hwnd.is_null() {
                PostMessageW(hwnd, WM_TOGGLE_ISLAND, 0, 0);
            }
        }
    }

    pub fn quit_island_from_app() {
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), w!("Luna Land · Island"));
            if !hwnd.is_null() {
                PostMessageW(hwnd, WM_QUIT_ALL, 0, 0);
            } else {
                std::process::exit(0);
            }
        }
    }

    pub fn wait_for_previous_instance_exit(max_wait_ms: u64) {
        let deadline = Instant::now() + Duration::from_millis(max_wait_ms);
        while Instant::now() < deadline {
            let hwnd = unsafe { FindWindowW(std::ptr::null(), w!("Luna Land · Island")) };
            if hwnd.is_null() {
                // Give Windows a brief moment to release the old executable file handle.
                std::thread::sleep(Duration::from_millis(180));
                return;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
    }

    pub fn focus_existing_app() -> bool {
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), w!("Luna Land · Island"));
            if !hwnd.is_null() {
                PostMessageW(hwnd, WM_OPEN_APP, 0, 0);
                return true;
            }
            false
        }
    }

    pub fn run(app: Shared, open_app_on_start: bool) -> std::io::Result<()> {
        struct UiOleGuard(bool);
        impl Drop for UiOleGuard {
            fn drop(&mut self) {
                if self.0 {
                    unsafe { windows::Win32::System::Ole::OleUninitialize() };
                }
            }
        }

        // Initialize STA + OLE before any COM call so DoDragDrop always succeeds on the Island UI thread.
        let _ole_guard = UiOleGuard(unsafe { windows::Win32::System::Ole::OleInitialize(None).is_ok() });
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }

        let cfg = app.config.lock().unwrap().clone();
        sync_autostart_entry(cfg.auto_start);
        let monitors = enumerate_monitors();
        let initial_mon = resolve_target_monitor(&cfg.monitor_mode, None);
        let mut vm = IslandViewModel::new(cfg);
        let clips_path = app.directory.join("clips.json");
        if let Ok(raw) = std::fs::read_to_string(&clips_path) {
            if let Ok(saved) = serde_json::from_str::<Vec<String>>(&raw) {
                vm.clips = saved.into_iter().take(200).collect();
            }
        }
        vm.monitor_count = monitors.len().max(1);
        vm.voice_ai_ready = is_local_ai_ready(&app.directory);
        vm.audio_outputs = win_audio::list_audio_outputs();
        let initial_audio_id = vm
            .audio_outputs
            .iter()
            .find(|d| d.is_default)
            .map(|d| d.id.clone());
        vm.privacy = query_privacy_usage();
        vm.phone_port = app.phone_port.load(std::sync::atomic::Ordering::SeqCst);
        vm.addresses = app.addresses.iter().map(|a| a.to_string()).collect();
        vm.selected_ip = app
            .preferred
            .map(|a| a.to_string())
            .or_else(|| vm.addresses.first().cloned());

        let vsync_ctrl = Arc::new((Mutex::new(false), Condvar::new()));
        let vsync_pending = Arc::new(AtomicBool::new(false));
        let vsync_stop = Arc::new(AtomicBool::new(false));

        let (bg_tx, bg_rx) = mpsc::channel();
        let initial_sync_store = LyricSyncStore::load(&app.directory);
        let mut host = Box::new(Host {
            hwnd: std::ptr::null_mut(),
            app,
            vm,
            renderer: IslandRenderer::new(),
            hits: Vec::with_capacity(48),
            dpi_scale: 1.0,
            tracking_mouse: false,
            anim_running: false,
            hidden_for_fullscreen: false,
            dialog_open: false,
            vsync_ctrl: vsync_ctrl.clone(),
            vsync_pending: vsync_pending.clone(),
            vsync_stop: vsync_stop.clone(),
            last_hovered_hit: None,
            last_eq_paint: Instant::now(),
            vel_w: 0.0,
            vel_h: 0.0,
            vel_r: 0.0,
            vel_y: 0.0,
            last_anim: Instant::now(),
            dib_dc: std::ptr::null_mut(),
            dib_bmp: std::ptr::null_mut(),
            dib_bits: std::ptr::null_mut(),
            dib_w: 0,
            dib_h: 0,
            last_canvas_mode: CanvasMode::Compact,
            keep_full_canvas: false,
            trim_scheduled: false,
            last_trim: Instant::now(),
            keyboard_active: false,
            last_lyric_track: String::new(),
            lyric_sync_store: initial_sync_store,
            lyric_fetched_duration: -1.0,
            auto_update_retry_count: 0,
            notified_update_version: String::new(),
            toast_until: None,
            hud_until: None,
            notice_until: None,
            power_confirm_until: None,
            media_clock: MediaClock::default(),
            media_poll_queued: false,
            last_thumb_sig: 0,
            cpu_sampler: CpuSampler::default(),
            prev_charging: None,
            last_brightness: None,
            last_volume: None,
            kbd_hook: std::ptr::null_mut(),
            osd_show_hook: std::ptr::null_mut(),
            osd_loc_hook: std::ptr::null_mut(),
            fg_hook: std::ptr::null_mut(),
            bright_notify: 0,
            bg_tx,
            bg_rx,
            media_poll_busy: false,
            poll_tick: 0,
            known_incoming_files: 0,
            known_incoming_note_id: None,
            prev_dl_sizes: HashMap::new(),
            prev_dl_time: Instant::now(),
            active_dl_names: Vec::new(),
            latest_release: None,
            pending_update_banner: None,
            tray_added: false,
            mini_override: None,
            ignore_next_lbuttonup: false,
            expanded_at: Instant::now(),
            last_click: None,
            pending_file_drag: None,
            scrub_drag: None,
            target_monitor: initial_mon,
            last_audio_device_id: initial_audio_id,
            voice_recorder: None,
            voice_started_at: None,
            voice_hotkey_registered: false,
            ai_hotkey_registered: false,
            ai_req_seq: 0,
            lyric_refetch_count: 0,
            open_grace_until: None,
            notif_poll_busy: false,
        });

        host.sync_library_from_shared(false);
        host.refresh_telemetry();

        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            TASKBAR_CREATED_MSG.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);
            let cls_name = w!("LunareDynamicIslandClass");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: LoadIconW(hinst, 1 as *const u16),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: cls_name,
                hIconSm: LoadIconW(hinst, 1 as *const u16),
            };
            RegisterClassExW(&wc);

            let ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let hwnd = CreateWindowExW(
                ex_style,
                cls_name,
                w!("Luna Land · Island"),
                WS_POPUP,
                0,
                0,
                200,
                80,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return Err(std::io::Error::other("CreateWindowExW failed"));
            }
            host.hwnd = hwnd;
            host.dpi_scale = monitor_dpi_scale(&host.target_monitor, hwnd);
            let hwnd_raw = hwnd as usize;
            std::thread::spawn(move || {
                SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
                let (lock, cv) = &*vsync_ctrl;
                loop {
                    let mut active = lock.lock().unwrap();
                    while !*active && !vsync_stop.load(Ordering::Acquire) {
                        active = cv.wait(active).unwrap();
                    }
                    drop(active);
                    if vsync_stop.load(Ordering::Acquire) {
                        break;
                    }
                    let hr = DwmFlush();
                    if hr != 0 {
                        std::thread::sleep(Duration::from_millis(7));
                    }
                    if vsync_stop.load(Ordering::Acquire) {
                        break;
                    }
                    if *lock.lock().unwrap() && !vsync_pending.swap(true, Ordering::AcqRel) {
                        PostMessageW(hwnd_raw as HWND, WM_VSYNC_TICK, 0, 0);
                    }
                }
            });

            let host_ptr = Box::into_raw(host);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, host_ptr as isize);
            DragAcceptFiles(hwnd, 1);

            let h = &mut *host_ptr;
            HOOK_TARGET_HWND.store(hwnd as usize, Ordering::Relaxed);
            set_media_wakeup(hwnd as usize, WM_MEDIA_CHANGED);
            HOOK_HUD_ENABLED.store(h.vm.config.hud_osd, Ordering::Relaxed);
            h.kbd_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_kbd_proc), hinst, 0);
            h.osd_show_hook = SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_SHOW,
                std::ptr::null_mut(),
                Some(osd_win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            h.osd_loc_hook = SetWinEventHook(
                EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_OBJECT_LOCATIONCHANGE,
                std::ptr::null_mut(),
                Some(osd_win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            h.fg_hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                std::ptr::null_mut(),
                Some(fg_win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            h.bright_notify = RegisterPowerSettingNotification(
                hwnd as HANDLE,
                &GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            );
            h.prev_charging = Some(h.vm.battery_charging);
            h.voice_hotkey_registered =
                RegisterHotKey(hwnd, HOTKEY_VOICE, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, 0x20) != 0;
            h.ai_hotkey_registered =
                RegisterHotKey(hwnd, HOTKEY_AI, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, 0x41) != 0;
            h.add_tray_icon(hinst);
            h.drain_agent_queue();
            h.write_agent_status();
            h.update_peek_state();
            h.paint();
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            h.ensure_topmost();
            SetTimer(hwnd, TIMER_SECOND, 1000, None);
            SetTimer(hwnd, TIMER_PEEK, 320, None);
            SetTimer(hwnd, TIMER_TRIM, 1500, None);
            SetTimer(hwnd, TIMER_AUTO_UPDATE, 12_000, None);
            if !h.vm.config.onboarded || h.vm.config.last_seen_version != APP_VERSION {
                SetTimer(hwnd, TIMER_TOUR_START, 750, None);
            }
            if open_app_on_start {
                crate::app_win::open_or_focus(h.app.clone());
            }

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let mut reclaimed = Box::from_raw(host_ptr);
            HOOK_TARGET_HWND.store(0, Ordering::Relaxed);
            set_media_wakeup(0, 0);
            if !reclaimed.kbd_hook.is_null() {
                let _ = UnhookWindowsHookEx(reclaimed.kbd_hook);
            }
            if !reclaimed.osd_show_hook.is_null() {
                let _ = UnhookWinEvent(reclaimed.osd_show_hook);
            }
            if !reclaimed.osd_loc_hook.is_null() {
                let _ = UnhookWinEvent(reclaimed.osd_loc_hook);
            }
            if !reclaimed.fg_hook.is_null() {
                let _ = UnhookWinEvent(reclaimed.fg_hook);
            }
            if reclaimed.bright_notify != 0 {
                let _ = UnregisterPowerSettingNotification(reclaimed.bright_notify);
            }
            if reclaimed.voice_hotkey_registered {
                let _ = UnregisterHotKey(reclaimed.hwnd, HOTKEY_VOICE);
            }
            if reclaimed.ai_hotkey_registered {
                let _ = UnregisterHotKey(reclaimed.hwnd, HOTKEY_AI);
            }
            reclaimed.voice_recorder = None;
            crate::shared::stop_phone_server(&reclaimed.app);
            reclaimed.vsync_stop.store(true, Ordering::Release);
            reclaimed.ensure_anim_timer(false);
            reclaimed.vsync_ctrl.1.notify_all();
            reclaimed.release_dib_cache();
            reclaimed.remove_tray_icon();
        }
        Ok(())
    }

    impl Host {
        fn add_tray_icon(&mut self, hinst: *mut c_void) {
            unsafe {
                let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
                nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = self.hwnd;
                nid.uID = 1;
                nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
                nid.uCallbackMessage = WM_TRAY;
                let ico = LoadIconW(hinst, 1 as *const u16);
                nid.hIcon = if ico.is_null() {
                    LoadIconW(std::ptr::null_mut(), 32512 as *const u16)
                } else {
                    ico
                };
                let tip = "Luna Land";
                for (i, u) in tip.encode_utf16().take(127).enumerate() {
                    nid.szTip[i] = u;
                }
                if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
                    self.tray_added = true;
                }
            }
        }

        fn remove_tray_icon(&mut self) {
            if !self.tray_added {
                return;
            }
            unsafe {
                let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
                nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = self.hwnd;
                nid.uID = 1;
                Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.tray_added = false;
        }

        fn toggle_mini_mode(&mut self) {
            unsafe {
                KillTimer(self.hwnd, TIMER_SINGLE_CLICK);
                KillTimer(self.hwnd, TIMER_HOVER_EXPAND);
                KillTimer(self.hwnd, TIMER_COLLAPSE);
            }
            let currently_mini = self.vm.peek_retracted && !self.vm.expanded;
            if currently_mini {
                let top_covered = is_top_edge_covered(self.hwnd, Some(self.target_monitor));
                self.mini_override = if top_covered { Some(false) } else { None };
                self.vm.peek_retracted = false;
                self.renderer.invalidate_compact();
                self.ensure_anim_timer(true);
                self.paint_frame();
            } else {
                self.mini_override = Some(true);
                self.vm.peek_retracted = true;
                self.vm.hovered_capsule = false;
                self.vm.pressed_capsule = false;
                if self.vm.expanded {
                    self.set_expanded(false);
                } else {
                    self.renderer.invalidate_compact();
                    self.ensure_anim_timer(true);
                    self.paint_frame();
                }
            }
        }

        fn handle_double_click(&mut self, lx: f32, ly: f32) {
            self.last_click = None;
            self.ignore_next_lbuttonup = true;
            self.vm.pressed_capsule = false;
            unsafe {
                KillTimer(self.hwnd, TIMER_SINGLE_CLICK);
                KillTimer(self.hwnd, TIMER_HOVER_EXPAND);
            }

            if !self.vm.expanded {
                if self.is_inside_capsule(lx, ly) {
                    self.toggle_mini_mode();
                }
                return;
            }

            let just_expanded = self.expanded_at.elapsed() < Duration::from_millis(450);
            let hit = self
                .hits
                .iter()
                .rev()
                .find(|h| lx >= h.x && lx <= h.x + h.w && ly >= h.y && ly <= h.y + h.h)
                .cloned();
            if let Some(h) = hit {
                if !just_expanded {
                    self.handle_action(h.action);
                    return;
                }
            }
            if self.is_inside_capsule(lx, ly) {
                self.toggle_mini_mode();
            }
        }

        fn update_peek_state(&mut self) {
            if self.hidden_for_fullscreen {
                return;
            }
            let top_covered = is_top_edge_covered(self.hwnd, Some(self.target_monitor));
            if self.mini_override == Some(false) && !top_covered {
                self.mini_override = None;
            }
            let want_mini = if self.vm.expanded || self.vm.pinned || self.vm.has_overlay() {
                false
            } else {
                match self.mini_override {
                    Some(forced) => forced,
                    None => self.vm.config.auto_peek && top_covered,
                }
            };
            if want_mini != self.vm.peek_retracted {
                self.vm.peek_retracted = want_mini;
                self.renderer.invalidate_compact();
                self.ensure_anim_timer(true);
            }
        }

        fn ensure_anim_timer(&mut self, on: bool) {
            if on && !self.anim_running {
                self.anim_running = true;
                self.last_anim = Instant::now();
                let (lock, cv) = &*self.vsync_ctrl;
                *lock.lock().unwrap() = true;
                cv.notify_one();
            } else if !on && self.anim_running {
                self.anim_running = false;
                let (lock, _) = &*self.vsync_ctrl;
                *lock.lock().unwrap() = false;
            }
        }

        fn release_dib_cache(&mut self) {
            unsafe {
                // DeleteDC BEFORE DeleteObject so the DIB bitmap is never deleted while selected into a DC
                if !self.dib_dc.is_null() {
                    DeleteDC(self.dib_dc);
                    self.dib_dc = std::ptr::null_mut();
                }
                if !self.dib_bmp.is_null() {
                    DeleteObject(self.dib_bmp);
                    self.dib_bmp = std::ptr::null_mut();
                }
                self.dib_bits = std::ptr::null_mut();
                self.dib_w = 0;
                self.dib_h = 0;
                self.renderer.reset_dirty_rect();
            }
        }

        fn cancel_scrub_drag(&mut self, release_capture: bool) {
            if self.scrub_drag.take().is_some() {
                self.vm.scrub_preview_ratio = None;
                if release_capture {
                    unsafe { ReleaseCapture() };
                }
                self.renderer.invalidate_expanded();
            }
        }

        fn set_keyboard_active(&mut self, active: bool) {
            if self.keyboard_active == active {
                return;
            }
            self.keyboard_active = active;
            unsafe {
                let ex = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
                if active {
                    SetWindowLongW(self.hwnd, GWL_EXSTYLE, (ex & !WS_EX_NOACTIVATE) as i32);
                    SetForegroundWindow(self.hwnd);
                    SetFocus(self.hwnd);
                } else {
                    SetWindowLongW(self.hwnd, GWL_EXSTYLE, (ex | WS_EX_NOACTIVATE) as i32);
                }
            }
        }

        fn set_expanded(&mut self, expand: bool) {
            if self.vm.expanded == expand {
                return;
            }
            self.vm.expanded = expand;
            self.vm.pressed_capsule = false;
            unsafe {
                KillTimer(self.hwnd, TIMER_HOVER_EXPAND);
                KillTimer(self.hwnd, TIMER_SINGLE_CLICK);
            }
            if expand {
                self.expanded_at = Instant::now();
                self.vm.toast = None;
                self.toast_until = None;
                self.vm.tour_step = None;
                if self.vm.update_banner.as_ref().is_some_and(|b| b.downloading.is_none()) {
                    self.pending_update_banner = self.vm.update_banner.take();
                }
                self.vm.scroll_y = 0.0;
                self.vm.tab_anim = 1.0;
                self.keep_full_canvas = true;
                self.trim_scheduled = false;
                unsafe { KillTimer(self.hwnd, TIMER_TRIM) };
                if self.vm.active_tab == Tab::Controls {
                    self.vm.sys = sample_system_stats(&mut self.cpu_sampler);
                }
                self.spawn_media_poll();
                self.renderer.invalidate_expanded();
                self.renderer
                    .warm_expanded_cache(&self.vm, self.dpi_scale, CanvasMode::Full);
                self.paint_frame();
                self.last_anim = Instant::now();
                self.ensure_anim_timer(true);
            } else {
                self.cancel_scrub_drag(true);
                self.vm.pinned = false;
                self.open_grace_until = None;
                self.vm.focused_field = None;
                self.set_keyboard_active(false);
                self.vm.editing_custom_focus = false;
                self.vm.hover_pos = None;
                self.last_hovered_hit = None;
                self.trim_scheduled = false;
                unsafe { KillTimer(self.hwnd, TIMER_TRIM) };
                self.renderer.invalidate_compact();
                self.update_peek_state();
                if self.vm.tour_step.is_none() && self.vm.update_banner.is_none() {
                    if let Some(banner) = self.pending_update_banner.take() {
                        self.vm.update_banner = Some(banner);
                        self.renderer.invalidate_overlay();
                    }
                }
                self.paint_frame();
                self.last_anim = Instant::now();
                self.ensure_anim_timer(true);
            }
        }

        fn show_notice(&mut self, msg: impl Into<String>) {
            let text = msg.into();
            if !self.vm.expanded {
                self.show_toast("L", "Luna Land", &text);
                return;
            }
            self.vm.notice = Some(text);
            self.notice_until = Some(Instant::now() + Duration::from_millis(2600));
            self.paint();
        }

        fn push_notification(&mut self, badge: &str, sender: &str, body: &str, kind: &str) {
            let clean_body = body.trim();
            if clean_body.is_empty() {
                return;
            }
            if self
                .vm
                .notifications
                .first()
                .is_some_and(|n| n.sender == sender && n.body == clean_body)
            {
                return;
            }
            let entry = crate::island_ui::NotificationEntry {
                badge: badge.chars().take(3).collect(),
                sender: sender.to_string(),
                body: clean_body.chars().take(240).collect(),
                time: local_time().hhmm(),
                kind: kind.to_string(),
                copy_text: clean_body.to_string(),
            };
            self.vm.notifications.insert(0, entry);
            if self.vm.notifications.len() > 20 {
                self.vm.notifications.truncate(20);
            }
            if !(self.vm.expanded && self.vm.active_tab == Tab::Notifications) {
                self.vm.unread_notifications = (self.vm.unread_notifications + 1).min(99);
            }
            self.renderer.invalidate_expanded();
        }

        fn show_toast(&mut self, badge: &str, sender: &str, body: &str) {
            let kind = if badge.eq_ignore_ascii_case("AI") {
                "agent"
            } else if badge.eq_ignore_ascii_case("HP") || badge.eq_ignore_ascii_case("TR") {
                "transfer"
            } else {
                "system"
            };
            self.push_notification(badge, sender, body, kind);
            if self.vm.config.silent || self.hidden_for_fullscreen {
                return;
            }
            if self.vm.expanded {
                self.show_notice(format!("{sender} · {body}"));
                return;
            }
            if self.vm.tour_step.is_some() || self.vm.update_banner.is_some() {
                return;
            }
            self.vm.toast = Some(ToastState {
                badge: badge.to_string(),
                sender: sender.to_string(),
                body: body.to_string(),
                copy_text: body.to_string(),
            });
            self.toast_until = Some(Instant::now() + Duration::from_secs(5));
            self.ensure_anim_timer(true);
            self.paint();
        }

        fn spawn_lyric_fetch(&mut self, track_key: String, title: String, artist: String, album: String, duration: f64) {
            let fetch_dur = if duration >= 15.0 { duration } else { 0.0 };
            self.lyric_fetched_duration = fetch_dur;
            self.vm.lyrics_loading = true;
            let tx = self.bg_tx.clone();
            let hwnd_raw = self.hwnd as usize;
            std::thread::spawn(move || {
                let cands = fetch_auto_lyrics_candidates(&title, &artist, &album, fetch_dur);
                let _ = tx.send(BgEvent::Lyrics(track_key, cands, fetch_dur));
                unsafe { PostMessageW(hwnd_raw as HWND, WM_BG_EVENT, 0, 0) };
            });
        }

        fn spawn_lyric_translation(&mut self) {
            if !self.vm.config.lyrics_translate || self.vm.lyrics.is_empty() {
                self.vm.lyric_translations.clear();
                self.vm.lyric_translating = false;
                return;
            }
            let track_key = self.last_lyric_track.clone();
            let cand_idx = self.vm.lyric_candidate_idx;
            let lines: Vec<String> = self.vm.lyrics.iter().map(|l| l.text.clone()).collect();
            let target_lang = if self.vm.config.is_en() { "en" } else { "id" }.to_string();
            let cache_dir = self.app.directory.clone();
            let cache_key = format!("{track_key}::v{cand_idx}::{}", lines.len());
            self.vm.lyric_translating = true;
            let tx = self.bg_tx.clone();
            let hwnd_raw = self.hwnd as usize;
            std::thread::spawn(move || {
                let trs = translate_lrc_lines(&lines, &target_lang, Some(&cache_dir), &cache_key);
                let _ = tx.send(BgEvent::LyricTranslations(track_key, cand_idx, trs));
                unsafe { PostMessageW(hwnd_raw as HWND, WM_BG_EVENT, 0, 0) };
            });
        }

        fn apply_lyric_candidate(&mut self, idx: usize, persist: bool) {
            if self.vm.lyric_candidates.is_empty() {
                return;
            }
            let safe_idx = idx.min(self.vm.lyric_candidates.len() - 1);
            self.vm.lyric_candidate_idx = safe_idx;
            let raw = self.vm.lyric_candidates[safe_idx].lrc.clone();
            self.vm.lyrics = parse_lrc(&raw);
            self.vm.lyric_translations.clear();
            self.vm.lyric_active_idx = None;
            self.vm.lyric_prev_idx = None;
            self.vm.lyric_scroll = 0.0;
            self.vm.lyric_scroll_vel = 0.0;
            if persist && !self.vm.media.title.trim().is_empty() {
                self.lyric_sync_store.set(
                    &self.vm.media.title,
                    &self.vm.media.artist,
                    self.vm.lyric_offset,
                    safe_idx,
                );
                let _ = self.lyric_sync_store.save(&self.app.directory);
            }
            self.sync_lyric_pill_width();
            if self.vm.config.lyrics_translate && !self.vm.lyrics.is_empty() {
                self.spawn_lyric_translation();
            }
            self.renderer.invalidate_compact();
            self.renderer.invalidate_expanded();
            if !self.vm.lyrics.is_empty() {
                self.last_anim = Instant::now();
                self.ensure_anim_timer(true);
            }
        }

        fn push_update_notification(&mut self, info: &UpdateCheckResult) {
            if self.notified_update_version == info.latest_version {
                return;
            }
            self.notified_update_version = info.latest_version.clone();
            // Remove older update cards so there is at most one active update reminder in Notifications
            self.vm.notifications.retain(|n| n.kind != "update");
            let en = self.vm.config.is_en();
            let sender = if en {
                format!("Update v{} Available", info.latest_version)
            } else {
                format!("Update v{} Tersedia", info.latest_version)
            };
            let body = if !info.notes.trim().is_empty() {
                info.notes.trim().to_string()
            } else if en {
                format!("Click Update to upgrade from v{}.", info.current_version)
            } else {
                format!("Klik Update untuk upgrade dari v{}.", info.current_version)
            };
            self.push_notification("UP", &sender, &body, "update");
        }

        fn refresh_clock_label(&mut self) -> bool {
            let next = format_idle_clock_label(
                local_time(),
                self.vm.config.clock_show_date,
                self.vm.config.is_en(),
            );
            if next != self.vm.clock_text {
                self.vm.clock_text = next;
                self.renderer.invalidate_compact();
                return true;
            }
            false
        }

        fn start_auto_update_check(&self) {
            let repo = self.vm.config.update_repo.clone();
            let tx = self.bg_tx.clone();
            let hwnd_raw = self.hwnd as usize;
            let _ = std::thread::Builder::new()
                .name("upd-auto".into())
                .stack_size(512 * 1024)
                .spawn(move || {
                    let res = check_latest_release(&repo);
                    let _ = tx.send(BgEvent::AutoUpdateChecked(res));
                    unsafe { PostMessageW(hwnd_raw as HWND, WM_BG_EVENT, 0, 0) };
                });
        }

        fn refresh_target_monitor(&mut self, force_repaint: bool) {
            let monitors = enumerate_monitors();
            self.vm.monitor_count = monitors.len().max(1);
            let cursor_pt = if self.vm.config.monitor_mode == "cursor" {
                let mut pt = POINT { x: 0, y: 0 };
                unsafe { GetCursorPos(&mut pt) };
                Some((pt.x, pt.y))
            } else {
                None
            };
            let next_mon = resolve_target_monitor(&self.vm.config.monitor_mode, cursor_pt);
            let next_dpi = monitor_dpi_scale(&next_mon, self.hwnd);
            let changed = next_mon != self.target_monitor || (next_dpi - self.dpi_scale).abs() > 0.01;
            self.target_monitor = next_mon;
            if changed {
                self.dpi_scale = next_dpi;
                self.release_dib_cache();
                self.renderer.invalidate_all();
                self.paint_frame();
            } else if force_repaint {
                self.paint_frame();
            }
        }

        fn start_voice_ai_install(&mut self) {
            if matches!(self.vm.voice_state, VoiceUiState::Installing { .. }) {
                return;
            }
            self.vm.voice_state = VoiceUiState::Installing {
                pct: 1,
                stage: "engine".into(),
            };
            self.renderer.invalidate_all();
            self.ensure_anim_timer(true);
            self.paint_frame();
            let dir = self.app.directory.clone();
            let tx = self.bg_tx.clone();
            let hwnd_raw = self.hwnd as usize;
            std::thread::spawn(move || {
                let tx_p = tx.clone();
                let res = install_local_ai(&dir, move |pct, stage| {
                    let _ = tx_p.send(BgEvent::VoiceInstallProgress(pct, stage.to_string()));
                    unsafe { PostMessageW(hwnd_raw as HWND, WM_BG_EVENT, 0, 0) };
                });
                let _ = tx.send(BgEvent::VoiceInstallDone(res));
                unsafe { PostMessageW(hwnd_raw as HWND, WM_BG_EVENT, 0, 0) };
            });
        }

        fn open_tab(&mut self, tab: Tab, pin: bool) {
            if self.vm.expanded {
                if self.vm.active_tab != tab {
                    self.handle_action(Action::SelectTab(tab));
                } else {
                    self.renderer.invalidate_expanded();
                    self.paint_frame();
                }
            } else {
                self.vm.active_tab = tab;
                self.vm.scroll_y = 0.0;
                self.set_expanded(true);
            }
            if pin {
                self.vm.pinned = true;
            }
        }

        fn toggle_voice_type(&mut self) {
            let en = self.vm.config.is_en();
            if matches!(
                self.vm.voice_state,
                VoiceUiState::Transcribing | VoiceUiState::Installing { .. }
            ) {
                return;
            }
            if let Some(rec) = self.voice_recorder.take() {
                self.voice_started_at = None;
                self.vm.voice_state = VoiceUiState::Transcribing;
                self.renderer.invalidate_all();
                self.ensure_anim_timer(true);
                self.paint_frame();

                let dir = self.app.directory.clone();
                let lang = self.vm.voice_lang;
                let tx = self.bg_tx.clone();
                let hwnd_raw = self.hwnd as usize;
                std::thread::spawn(move || {
                    let res = rec.stop_and_take_samples().and_then(|samples| {
                        if samples.len() < 4000 {
                            return Err("Recording too short, speak a bit longer.".into());
                        }
                        if !has_speech_energy(&samples) {
                            return Ok(String::new());
                        }
                        let wav = std::env::temp_dir().join("luna-land-voice.wav");
                        write_pcm16_mono_wav(&wav, 16_000, &samples)?;
                        let text = transcribe_wav_local(&dir, &wav, lang);
                        let _ = std::fs::remove_file(&wav);
                        text
                    });
                    let _ = tx.send(BgEvent::VoiceTranscribed(res));
                    unsafe { PostMessageW(hwnd_raw as HWND, WM_BG_EVENT, 0, 0) };
                });
                return;
            }

            self.vm.voice_ai_ready = is_local_ai_ready(&self.app.directory);
            if !self.vm.voice_ai_ready {
                self.hidden_for_fullscreen = false;
                unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
                self.ensure_topmost();
                self.vm.control_sub = 2;
                self.open_tab(Tab::Controls, true);
                self.show_notice(if en {
                    "Click Install Local AI (~86 MB) once to enable offline Voice Type."
                } else {
                    "Klik Pasang AI Lokal (~86 MB) sekali untuk mengaktifkan Ketik Suara."
                });
                return;
            }

            match VoiceRecorder::start() {
                Ok(rec) => {
                    self.hidden_for_fullscreen = false;
                    unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
                    self.ensure_topmost();
                    if self.vm.expanded {
                        self.set_expanded(false);
                    }
                    self.vm.toast = None;
                    self.toast_until = None;
                    self.vm.hud = None;
                    self.hud_until = None;
                    self.vm.peek_retracted = false;
                    self.voice_recorder = Some(rec);
                    self.voice_started_at = Some(Instant::now());
                    self.vm.voice_state = VoiceUiState::Recording {
                        elapsed_sec: 0.0,
                        level: 0.08,
                    };
                    self.renderer.invalidate_compact();
                    self.last_anim = Instant::now();
                    self.ensure_anim_timer(true);
                    self.paint_frame();
                }
                Err(e) => {
                    self.vm.voice_state = VoiceUiState::Error(e.clone());
                    self.show_toast("L", "Voice Type", &e);
                }
            }
        }

        fn maybe_reveal_pending_update(&mut self) {
            if self.vm.tour_step.is_none()
                && self.vm.update_banner.is_none()
                && !self.vm.expanded
                && !self.hidden_for_fullscreen
            {
                if let Some(banner) = self.pending_update_banner.take() {
                    self.vm.toast = None;
                    self.toast_until = None;
                    self.vm.peek_retracted = false;
                    self.vm.update_banner = Some(banner);
                    self.renderer.invalidate_overlay();
                    self.last_anim = Instant::now();
                    self.ensure_anim_timer(true);
                    self.paint_frame();
                }
            }
        }

        fn show_hud(&mut self, hud: HudKind, duration_ms: u64) {
            if !self.vm.config.hud_osd || self.hidden_for_fullscreen {
                return;
            }
            self.vm.hud = Some(hud);
            self.hud_until = Some(Instant::now() + Duration::from_millis(duration_ms));
            self.renderer.invalidate_compact();
            self.ensure_anim_timer(true);
            self.paint_frame();
        }

        fn check_charger_event(&mut self) {
            let (pct_opt, charging) = battery_status();
            self.vm.battery_pct = pct_opt;
            self.vm.battery_charging = charging;
            if let Some(prev) = self.prev_charging {
                if prev != charging {
                    self.prev_charging = Some(charging);
                    let pct = pct_opt.unwrap_or(100);
                    self.show_hud(HudKind::Charger { pct, charging }, 2600);
                }
            } else {
                self.prev_charging = Some(charging);
            }
        }

        fn write_agent_status(&self) {
            let (vol, muted) = match win_audio::get_master_volume() {
                Some((v, m)) => (Some((v * 100.0).round() as u8), Some(m)),
                None => (None, None),
            };
            let mic_muted = win_audio::is_mic_muted();
            let (files_count, notes_count, paired) = {
                let lib = self.app.library.lock().unwrap();
                (lib.files.len(), lib.notes.len(), lib.pairing.is_some())
            };
            let snap = AgentStatusSnapshot {
                version: crate::updater::APP_VERSION.into(),
                updated_at_epoch: now_unix_epoch(),
                paired,
                direct_ap_active: crate::shared::current_direct_ap(&self.app).is_some(),
                expanded: self.vm.expanded,
                active_activity: self.vm.agent_activity.as_ref().map(|a| AgentStatusActivity {
                    title: a.title.clone(),
                    detail: a.detail.clone(),
                    progress: a.progress,
                }),
                timer: AgentStatusTimer {
                    running: self.vm.timer_running,
                    is_break: self.vm.timer_is_break,
                    remaining_sec: self.vm.timer_seconds,
                    focus_minutes: self.vm.config.focus_minutes,
                },
                media: AgentStatusMedia {
                    available: self.vm.media.available,
                    title: self.vm.media.title.clone(),
                    artist: self.vm.media.artist.clone(),
                    album: self.vm.media.album.clone(),
                    app: crate::win_media::clean_app_name(&self.vm.media.app),
                    playing: self.vm.media.playing,
                    position_sec: self.vm.media.position,
                    duration_sec: self.vm.media.duration,
                },
                volume_pct: vol,
                muted,
                mic_muted,
                todo_total: self.vm.config.todos.len(),
                todo_done: self.vm.config.todos.iter().filter(|t| t.done).count(),
                transfer_files_count: files_count,
                notes_count,
                glass_theme: self.vm.config.glass_theme.clone(),
            };
            let _ = write_status_snapshot(&self.app.directory, &snap);
        }

        fn drain_agent_queue(&mut self) {
            let cmds = drain_queue(&self.app.directory);
            if cmds.is_empty() {
                return;
            }
            let en = self.vm.config.is_en();
            for cmd in cmds {
                match cmd {
                    AgentCommand::DropFile {
                        path,
                        message,
                        open_transfer,
                    } => {
                        let p = PathBuf::from(&path);
                        if let Ok(meta) = std::fs::metadata(&p) {
                            if meta.is_file() {
                                if meta.len() > crate::shared::MAX_LOCAL_FILE_BYTES {
                                    self.show_toast(
                                        "AI",
                                        "AI Agent",
                                        if en {
                                            "File exceeds 4 GB transfer limit"
                                        } else {
                                            "File melebihi batas transfer 4 GB"
                                        },
                                    );
                                } else if meta.len() > 32 * 1024 * 1024 {
                                    // Copy large files off the UI thread so animations never hitch
                                    let app_bg = Arc::clone(&self.app);
                                    let auto_share = self.vm.pairing_key.is_some();
                                    let msg_bg = message.clone();
                                    std::thread::spawn(move || {
                                        let res = add_local_file(&app_bg, &p, auto_share);
                                        let body = match res {
                                            Ok(entry) => msg_bg.unwrap_or_else(|| {
                                                if en {
                                                    format!("{} ready in Phone Transfer", entry.name)
                                                } else {
                                                    format!("{} siap dikirim ke HP", entry.name)
                                                }
                                            }),
                                            Err(e) => format!("Transfer failed: {e}"),
                                        };
                                        let _ = crate::agent_bridge::enqueue_command(
                                            &app_bg.directory,
                                            &AgentCommand::ReloadConfig,
                                        );
                                        let _ = crate::agent_bridge::enqueue_command(
                                            &app_bg.directory,
                                            &AgentCommand::Notify {
                                                title: "AI Agent".into(),
                                                body,
                                                open_tab: if open_transfer {
                                                    Some("transfer".into())
                                                } else {
                                                    None
                                                },
                                            },
                                        );
                                    });
                                } else {
                                    let auto_share = self.vm.pairing_key.is_some();
                                    if let Ok(entry) = add_local_file(&self.app, &p, auto_share) {
                                        self.sync_library_from_shared(false);
                                        if open_transfer {
                                            self.open_tab(Tab::Transfer, true);
                                        }
                                        let body = message.unwrap_or_else(|| {
                                            if en {
                                                format!("{} ready in Phone Transfer", entry.name)
                                            } else {
                                                format!("{} siap dikirim ke HP", entry.name)
                                            }
                                        });
                                        self.show_toast("AI", "AI Agent", &body);
                                    }
                                }
                            }
                        }
                    }
                    AgentCommand::SendNote { text, title } => {
                        if !text.trim().is_empty() {
                            {
                                let mut lib = self.app.library.lock().unwrap();
                                if lib.notes.len() >= 30 {
                                    lib.notes.remove(0);
                                }
                                lib.notes.push(Note::new(false, text.clone()));
                                let _ = persist_notes(&self.app.directory, &lib.notes);
                            }
                            self.sync_library_from_shared(false);
                            let sender = title.as_deref().unwrap_or("AI Agent");
                            self.show_toast("AI", sender, &text);
                        }
                    }
                    AgentCommand::SetActivity {
                        title,
                        detail,
                        progress,
                    } => {
                        self.vm.agent_activity = Some(AgentActivity {
                            title,
                            detail,
                            progress,
                        });
                        self.renderer.invalidate_compact();
                        self.ensure_anim_timer(true);
                        self.paint_frame();
                    }
                    AgentCommand::ClearActivity { message } => {
                        self.vm.agent_activity = None;
                        self.renderer.invalidate_compact();
                        self.ensure_anim_timer(true);
                        if let Some(m) = message {
                            self.show_toast("AI", "AI Agent", &m);
                        } else {
                            self.paint_frame();
                        }
                    }
                    AgentCommand::Toast { title, body } => {
                        self.show_toast("AI", &title, &body);
                    }
                    AgentCommand::Notify {
                        title,
                        body,
                        open_tab,
                    } => {
                        if let Some(tab_name) = open_tab.as_deref() {
                            let tab = match tab_name {
                                "music" => Some(Tab::Music),
                                "notifications" => Some(Tab::Notifications),
                                "transfer" => Some(Tab::Transfer),
                                "focus" => Some(Tab::Focus),
                                "capture" => Some(Tab::Capture),
                                "controls" => Some(Tab::Controls),
                                "ai" => Some(Tab::Ai),
                                "settings" => Some(Tab::Settings),
                                _ => None,
                            };
                            if let Some(t) = tab {
                                self.open_tab(t, true);
                            }
                        }
                        self.show_toast("AI", &title, &body);
                    }
                    AgentCommand::Timer {
                        action,
                        minutes,
                        message,
                    } => {
                        match action.as_str() {
                            "set" => {
                                if let Some(m) = minutes {
                                    let clamped = (m as i32).clamp(1, 180);
                                    self.vm.config.focus_minutes = clamped;
                                    self.vm.timer_is_break = false;
                                    self.vm.timer_seconds = clamped * 60;
                                    self.save_config();
                                }
                            }
                            "start" => {
                                if let Some(m) = minutes {
                                    let clamped = (m as i32).clamp(1, 180);
                                    self.vm.config.focus_minutes = clamped;
                                    self.vm.timer_is_break = false;
                                    self.vm.timer_seconds = clamped * 60;
                                    self.save_config();
                                } else if self.vm.timer_seconds <= 0 {
                                    self.vm.timer_seconds = self.vm.config.focus_minutes.max(1) * 60;
                                }
                                self.vm.timer_running = true;
                            }
                            "pause" => {
                                self.vm.timer_running = false;
                            }
                            "break" => {
                                let mins = minutes.unwrap_or(5).clamp(1, 60) as i32;
                                self.vm.timer_is_break = true;
                                self.vm.timer_seconds = mins * 60;
                                self.vm.timer_running = true;
                            }
                            "reset" => {
                                self.vm.timer_running = false;
                                self.vm.timer_is_break = false;
                                self.vm.timer_seconds = self.vm.config.focus_minutes.max(1) * 60;
                            }
                            _ => {}
                        }
                        self.renderer.invalidate_compact();
                        self.renderer.invalidate_expanded();
                        self.ensure_anim_timer(true);
                        if let Some(m) = message {
                            self.show_toast("AI", "Timer", &m);
                        } else {
                            self.paint_frame();
                        }
                    }
                    AgentCommand::Media { action, volume } => {
                        match action.as_str() {
                            "play_pause" => {
                                send_vk(0xB3);
                                self.spawn_media_poll();
                            }
                            "next" => {
                                send_vk(0xB0);
                                self.spawn_media_poll();
                            }
                            "previous" => {
                                send_vk(0xB1);
                                self.spawn_media_poll();
                            }
                            "mute_toggle" => {
                                if let Some((v, m)) = win_audio::toggle_master_mute() {
                                    let pct = (v * 100.0).round() as u8;
                                    self.last_volume = Some((pct, m));
                                    if self.vm.config.hud_osd && !self.vm.expanded {
                                        self.show_hud(HudKind::Volume { pct, muted: m }, 1800);
                                    }
                                }
                            }
                            "set_volume" => {
                                if let Some(pct_req) = volume {
                                    let scalar = (pct_req.min(100) as f32) / 100.0;
                                    if let Some((v, m)) = win_audio::set_master_volume(scalar) {
                                        let pct = (v * 100.0).round() as u8;
                                        self.last_volume = Some((pct, m));
                                        if self.vm.config.hud_osd && !self.vm.expanded {
                                            self.show_hud(HudKind::Volume { pct, muted: m }, 1800);
                                        }
                                    }
                                }
                            }
                            "mic_mute" => {
                                if let Ok(true) = win_audio::set_mic_mute(true) {
                                    self.vm.mic_muted = Some(true);
                                    self.paint();
                                }
                            }
                            "mic_unmute" => {
                                if let Ok(true) = win_audio::set_mic_mute(false) {
                                    self.vm.mic_muted = Some(false);
                                    self.paint();
                                }
                            }
                            _ => {}
                        }
                    }
                    AgentCommand::ReloadConfig => {
                        let reloaded = UiConfig::load(&self.app.directory);
                        {
                            let mut shared_cfg = self.app.config.lock().unwrap();
                            *shared_cfg = reloaded.clone();
                        }
                        HOOK_HUD_ENABLED.store(reloaded.hud_osd, Ordering::Release);
                        self.vm.config = reloaded;
                        self.refresh_clock_label();
                        self.refresh_target_monitor(false);
                        self.update_peek_state();
                        self.renderer.invalidate_compact();
                        self.renderer.invalidate_expanded();
                        self.last_anim = Instant::now();
                        self.ensure_anim_timer(true);
                        self.paint();
                    }
                }
            }
            self.write_agent_status();
        }

        fn save_config(&mut self) {
            {
                let mut shared_cfg = self.app.config.lock().unwrap();
                *shared_cfg = self.vm.config.clone();
            }
            let _ = self.vm.config.save(&self.app.directory);
        }

        fn refresh_telemetry(&mut self) {
            self.vm.memory = memory_metrics();
            let (pct, chg) = battery_status();
            self.vm.battery_pct = pct;
            self.vm.battery_charging = chg;
            if (self.vm.expanded && self.vm.active_tab == Tab::Controls) || self.vm.config.show_sys_pill {
                self.vm.sys = sample_system_stats(&mut self.cpu_sampler);
            }
            if self.vm.expanded && self.vm.active_tab == Tab::Controls {
                self.vm.mic_muted = win_audio::is_mic_muted();
            }
        }

        fn sync_library_from_shared(&mut self, notify: bool) {
            let mut cfg_changed = false;
            let mut peek_changed = false;
            let mut lyrics_toggled_on = false;
            let mut translate_toggled_on = false;
            let mut clock_or_dl_changed = false;
            let mut theme_changed = false;
            {
                let shared_cfg = self.app.config.lock().unwrap();
                if shared_cfg.language != self.vm.config.language
                    || shared_cfg.notch_mode != self.vm.config.notch_mode
                    || shared_cfg.auto_peek != self.vm.config.auto_peek
                    || shared_cfg.auto_start != self.vm.config.auto_start
                    || shared_cfg.hud_osd != self.vm.config.hud_osd
                    || shared_cfg.show_sys_pill != self.vm.config.show_sys_pill
                    || shared_cfg.fullscreen_auto_hide != self.vm.config.fullscreen_auto_hide
                    || shared_cfg.silent != self.vm.config.silent
                    || shared_cfg.auto_break != self.vm.config.auto_break
                    || shared_cfg.auto_lyrics != self.vm.config.auto_lyrics
                    || shared_cfg.lyrics_translate != self.vm.config.lyrics_translate
                    || shared_cfg.lyric_karaoke != self.vm.config.lyric_karaoke
                    || shared_cfg.show_clock_idle != self.vm.config.show_clock_idle
                    || shared_cfg.clock_show_date != self.vm.config.clock_show_date
                    || shared_cfg.show_downloads_pill != self.vm.config.show_downloads_pill
                    || shared_cfg.mirror_pc_notifications != self.vm.config.mirror_pc_notifications
                    || shared_cfg.focus_minutes != self.vm.config.focus_minutes
                    || shared_cfg.monitor_mode != self.vm.config.monitor_mode
                    || shared_cfg.glass_theme != self.vm.config.glass_theme
                    || shared_cfg.ai_provider != self.vm.config.ai_provider
                    || shared_cfg.ai_api_key != self.vm.config.ai_api_key
                    || shared_cfg.ai_model != self.vm.config.ai_model
                {
                    let focus_changed = shared_cfg.focus_minutes != self.vm.config.focus_minutes;
                    let lyrics_changed = shared_cfg.auto_lyrics != self.vm.config.auto_lyrics;
                    let tr_changed = shared_cfg.lyrics_translate != self.vm.config.lyrics_translate
                        || shared_cfg.language != self.vm.config.language;
                    clock_or_dl_changed = shared_cfg.show_clock_idle != self.vm.config.show_clock_idle
                        || shared_cfg.clock_show_date != self.vm.config.clock_show_date
                        || shared_cfg.show_downloads_pill != self.vm.config.show_downloads_pill
                        || shared_cfg.language != self.vm.config.language;
                    if shared_cfg.show_clock_idle && !self.vm.config.show_clock_idle {
                        self.mini_override = None;
                        self.vm.peek_retracted = false;
                    }
                    let monitor_changed = shared_cfg.monitor_mode != self.vm.config.monitor_mode;
                    theme_changed = shared_cfg.glass_theme != self.vm.config.glass_theme;
                    peek_changed = shared_cfg.auto_peek != self.vm.config.auto_peek
                        || shared_cfg.notch_mode != self.vm.config.notch_mode
                        || monitor_changed;
                    HOOK_HUD_ENABLED.store(shared_cfg.hud_osd, Ordering::Relaxed);
                    self.vm.config = shared_cfg.clone();
                    if focus_changed && !self.vm.timer_running && !self.vm.timer_is_break {
                        self.vm.timer_seconds = self.vm.config.focus_minutes * 60;
                    }
                    if lyrics_changed {
                        if self.vm.config.auto_lyrics {
                            self.last_lyric_track.clear();
                            lyrics_toggled_on = true;
                        } else {
                            self.vm.lyrics.clear();
                            self.vm.lyric_candidates.clear();
                            self.vm.lyric_translations.clear();
                            self.vm.lyrics_loading = false;
                        }
                    }
                    if tr_changed {
                        if self.vm.config.lyrics_translate && !self.vm.lyrics.is_empty() {
                            translate_toggled_on = true;
                        } else {
                            self.vm.lyric_translations.clear();
                            self.vm.lyric_translating = false;
                        }
                    }
                    cfg_changed = true;
                }
            }
            if clock_or_dl_changed {
                self.refresh_clock_label();
                self.renderer.invalidate_compact();
                self.ensure_anim_timer(true);
            }
            if theme_changed && self.vm.config.glass_theme != "obsidian" {
                self.last_anim = Instant::now();
                self.ensure_anim_timer(true);
            }
            if translate_toggled_on {
                self.spawn_lyric_translation();
            }
            if lyrics_toggled_on {
                self.spawn_media_poll();
            }
            if peek_changed {
                self.refresh_target_monitor(false);
                self.update_peek_state();
                self.ensure_anim_timer(true);
            }

            let lib = self.app.library.lock().unwrap();
            let pair_port = self.app.phone_port.load(std::sync::atomic::Ordering::SeqCst);
            let direct = crate::shared::current_direct_ap(&self.app);
            let direct_changed = self.vm.direct_ap.as_ref().map(|d| &d.ssid) != direct.as_ref().map(|d| &d.ssid);
            let paired_changed = self.vm.pairing_key != lib.pairing || self.vm.phone_port != pair_port || direct_changed;
            self.vm.phone_port = pair_port;
            self.vm.pairing_key = lib.pairing.clone();
            if direct_changed {
                if let Some(ref d) = direct {
                    self.vm.selected_ip = Some(d.ip.clone());
                    self.vm.direct_qr_step = 0;
                } else {
                    let (addrs, pref) = crate::shared::detect_lan_networks();
                    self.vm.addresses = addrs.into_iter().map(|a| a.to_string()).collect();
                    self.vm.selected_ip = pref.map(|a| a.to_string());
                }
                self.vm.direct_ap = direct;
            }

            let mut incoming_count = 0usize;
            let mut latest_incoming_name: Option<String> = None;
            let files: Vec<ShelfFileView> = lib
                .files
                .iter()
                .rev()
                .map(|f| {
                    if f.incoming {
                        incoming_count += 1;
                        if latest_incoming_name.is_none() {
                            latest_incoming_name = Some(f.name.clone());
                        }
                    }
                    let shared = lib.pairing.is_some() && f.shared_with == lib.pairing;
                    ShelfFileView {
                        id: f.id.to_string(),
                        name: f.name.clone(),
                        bytes: f.bytes,
                        incoming: f.incoming,
                        shared,
                    }
                })
                .collect();

            let mut newest_phone_note: Option<(String, String)> = None;
            let notes: Vec<ShelfNoteView> = lib
                .notes
                .iter()
                .rev()
                .map(|n| {
                    if n.incoming && newest_phone_note.is_none() {
                        newest_phone_note = Some((n.id.to_string(), n.text.clone()));
                    }
                    ShelfNoteView {
                        id: n.id.to_string(),
                        incoming: n.incoming,
                        text: n.text.clone(),
                    }
                })
                .collect();
            drop(lib);

            let changed = cfg_changed || paired_changed || files.len() != self.vm.files.len() || notes.len() != self.vm.notes.len();
            self.vm.files = files;
            self.vm.notes = notes;
            if paired_changed {
                self.rebuild_qr();
                self.ensure_anim_timer(true);
            }

            let newest_note_id = newest_phone_note.as_ref().map(|(id, _)| id.clone());
            if notify {
                if incoming_count > self.known_incoming_files {
                    if let Some(name) = latest_incoming_name {
                        let sender = if self.vm.config.is_en() { "File from Phone" } else { "File dari HP" };
                        self.show_toast("HP", sender, &name);
                    }
                }
                if let Some((ref nid, ref msg)) = newest_phone_note {
                    if self.known_incoming_note_id.as_deref() != Some(nid.as_str()) {
                        let sender = if self.vm.config.is_en() { "Message from Phone" } else { "Pesan dari HP" };
                        self.show_toast("HP", sender, msg);
                    }
                }
            }
            self.known_incoming_files = incoming_count;
            self.known_incoming_note_id = newest_note_id;
            if changed {
                self.paint();
            }
        }

        fn rebuild_qr(&mut self) {
            let payload = if let Some(ref ap) = self.vm.direct_ap {
                if self.vm.direct_qr_step == 0 {
                    Some(ap.wifi_qr_payload())
                } else {
                    self.vm.pairing_key.as_ref().map(|key| {
                        format!("http://{}:{}/{key}/", ap.ip, self.vm.phone_port)
                    })
                }
            } else if let (Some(key), Some(ip)) = (&self.vm.pairing_key, &self.vm.selected_ip) {
                (self.vm.phone_port > 0).then(|| format!("http://{ip}:{}/{key}/", self.vm.phone_port))
            } else {
                None
            };
            if let Some(data) = payload {
                if let Ok(code) = QrCode::new(data.as_bytes()) {
                    let side = code.width();
                    let cells: Vec<bool> = code
                        .to_colors()
                        .iter()
                        .map(|&c| c == qrcode::Color::Dark)
                        .collect();
                    self.vm.qr_side = side;
                    self.vm.qr_cells = cells;
                    return;
                }
            }
            self.vm.qr_side = 0;
            self.vm.qr_cells.clear();
        }

        fn spawn_media_poll(&mut self) {
            if self.media_poll_busy {
                self.media_poll_queued = true;
                return;
            }
            let tx = self.bg_tx.clone();
            let hwnd_raw = self.hwnd as usize;
            let cached_sig = (self.last_thumb_sig != 0).then_some(self.last_thumb_sig);
            let queued = request_media_poll(cached_sig, move |snap| {
                let _ = tx.send(BgEvent::Media(snap));
                unsafe { PostMessageW(hwnd_raw as HWND, WM_BG_EVENT, 0, 0) };
            });
            if queued {
                self.media_poll_busy = true;
                self.media_poll_queued = false;
            }
        }

        fn maybe_write_debug_lyric_state(&self) {
            let Ok(path) = std::env::var("LUNA_DEBUG_LYRIC_STATE") else {
                return;
            };
            if path.trim().is_empty() {
                return;
            }
            let active = self.vm.current_lyric_info();
            let source = self
                .vm
                .lyric_candidates
                .get(self.vm.lyric_candidate_idx)
                .map(|c| c.source.as_str())
                .unwrap_or("none");
            let payload = serde_json::json!({
                "app": self.vm.media.app,
                "title": self.vm.media.title,
                "artist": self.vm.media.artist,
                "album": self.vm.media.album,
                "playing": self.vm.media.playing,
                "raw_position": self.vm.media.raw_position,
                "playhead_position": self.vm.media.position,
                "duration": self.vm.media.duration,
                "has_timeline": self.vm.media.has_timeline,
                "global_offset": self.vm.config.lyric_global_offset,
                "song_offset": self.vm.lyric_offset,
                "candidate_idx": self.vm.lyric_candidate_idx,
                "candidate_count": self.vm.lyric_candidates.len(),
                "source": source,
                "line_count": self.vm.lyrics.len(),
                "active_idx": active.map(|(i, _, _)| i),
                "active_line": active.map(|(_, txt, _)| txt),
                "active_translation": self.vm.current_lyric_translation(),
            });
            let _ = std::fs::write(path, payload.to_string());
        }

        fn handle_bg_events(&mut self) {
            while let Ok(ev) = self.bg_rx.try_recv() {
                match ev {
                    BgEvent::Media(snap) => {
                        self.media_poll_busy = false;
                        let was_active = self.vm.has_compact_activity();
                        let mut thumb_changed = false;
                        let mut track_changed = false;
                        let mut hard_seeked = false;
                        let same_playing_track = snap.available
                            && self.vm.media.available
                            && self.vm.media.playing
                            && snap.playing
                            && self.vm.media.title == snap.title
                            && self.vm.media.artist == snap.artist;
                        let now_m = Instant::now();
                        if snap.available {
                            if snap.thumb_sig != self.last_thumb_sig {
                                self.last_thumb_sig = snap.thumb_sig;
                                thumb_changed = true;
                                if self.vm.album_rgba.is_some() {
                                    self.vm.prev_album_rgba = self.vm.album_rgba.take();
                                }
                                self.vm.album_rgba = snap
                                    .thumbnail_raw
                                    .as_deref()
                                    .and_then(decode_album_cover);
                                if self.vm.album_rgba.is_some() {
                                    self.vm.track_anim = 0.0;
                                }
                            }

                            let track_key = format!("{}::{}", snap.title.trim(), snap.artist.trim());
                            track_changed = !snap.title.trim().is_empty() && track_key != self.last_lyric_track;
                            if track_changed {
                                self.vm.track_anim = 0.0;
                            }
                            let prev_dur = self.vm.media.duration;
                            hard_seeked = self.media_clock.apply(&snap, track_changed, now_m);

                            if self.vm.config.auto_lyrics && track_changed {
                                self.last_lyric_track = track_key.clone();
                                self.lyric_refetch_count = 0;
                                self.vm.lyrics.clear();
                                self.vm.lyric_candidates.clear();
                                self.vm.lyric_candidate_idx = 0;
                                self.vm.lyric_translations.clear();
                                self.vm.lyric_translating = false;
                                self.vm.lyric_active_idx = None;
                                self.vm.lyric_prev_idx = None;
                                self.vm.lyric_prev_text.clear();
                                self.vm.lyric_scroll = 0.0;
                                self.vm.lyric_scroll_vel = 0.0;
                                self.vm.lyric_anim = 1.0;
                                self.vm.lyric_offset = self
                                    .lyric_sync_store
                                    .get(&snap.title, &snap.artist)
                                    .map(|p| p.offset)
                                    .unwrap_or(0.0);
                                // Guard against Spotify sending the previous track's duration right before TimelinePropertiesChanged
                                let initial_dur = if prev_dur >= 15.0
                                    && (snap.duration - prev_dur).abs() < 0.05
                                    && self.media_clock.base_pos < 0.05
                                {
                                    0.0
                                } else {
                                    snap.duration
                                };
                                self.spawn_lyric_fetch(
                                    track_key,
                                    snap.title.clone(),
                                    snap.artist.clone(),
                                    snap.album.clone(),
                                    initial_dur,
                                );
                            } else if self.vm.config.auto_lyrics
                                && !track_changed
                                && self.lyric_refetch_count < 2
                                && snap.duration >= 15.0
                                && (snap.duration - self.lyric_fetched_duration).abs() >= 3.0
                                && !snap.title.trim().is_empty()
                            {
                                // Re-fetch once the real track duration settles from SMTC (capped at 2 to prevent livestream loops)
                                self.lyric_refetch_count = self.lyric_refetch_count.saturating_add(1);
                                self.spawn_lyric_fetch(
                                    track_key,
                                    snap.title.clone(),
                                    snap.artist.clone(),
                                    snap.album.clone(),
                                    snap.duration,
                                );
                            }
                        } else {
                            self.media_clock.reset(now_m);
                            self.last_thumb_sig = 0;
                            self.vm.prev_album_rgba = None;
                            self.vm.album_rgba = None;
                            self.vm.track_anim = 1.0;
                            self.vm.lyrics_loading = false;
                            self.vm.lyrics.clear();
                            self.vm.lyric_candidates.clear();
                            self.vm.lyric_candidate_idx = 0;
                            self.vm.lyric_translations.clear();
                            self.vm.lyric_translating = false;
                            self.vm.lyric_active_idx = None;
                            self.vm.lyric_prev_idx = None;
                            self.vm.lyric_prev_text.clear();
                            self.last_lyric_track.clear();
                            self.lyric_refetch_count = 0;
                        }
                        let mut snap_synced = snap;
                        if snap_synced.available {
                            snap_synced.position = self.media_clock.position(now_m, snap_synced.duration);
                        }
                        let prev_playing = self.vm.media.playing;
                        self.vm.media = snap_synced;
                        if hard_seeked && !self.vm.media.playing {
                            self.vm.lyric_active_idx = self.vm.current_lyric_info().map(|(i, _, _)| i);
                            self.vm.lyric_scroll = 0.0;
                            self.sync_lyric_pill_width();
                        }
                        if thumb_changed || !self.vm.media.available {
                            self.vm.sync_album_accent_target(false);
                        }
                        if track_changed || self.vm.media.playing != prev_playing {
                            self.write_agent_status();
                        }
                        self.maybe_write_debug_lyric_state();
                        let active_changed = self.vm.has_compact_activity() != was_active;
                        if active_changed || self.vm.media.playing || self.vm.is_accent_transitioning() {
                            self.ensure_anim_timer(true);
                        }
                        if !same_playing_track || thumb_changed || track_changed || hard_seeked || active_changed {
                            self.paint();
                        }
                        if self.media_poll_queued {
                            self.spawn_media_poll();
                        }
                    }
                    BgEvent::Lyrics(track_key, cands, fetched_dur) => {
                        if track_key == self.last_lyric_track
                            && (fetched_dur - self.lyric_fetched_duration).abs() <= 0.5
                        {
                            self.vm.lyrics_loading = false;
                            if !cands.is_empty() {
                                let saved = self
                                    .lyric_sync_store
                                    .get(&self.vm.media.title, &self.vm.media.artist);
                                self.vm.lyric_offset = saved.as_ref().map(|p| p.offset).unwrap_or(0.0);
                                let chosen_idx = saved
                                    .as_ref()
                                    .map(|p| p.candidate_idx)
                                    .unwrap_or(0)
                                    .min(cands.len() - 1);
                                self.vm.lyric_candidates = cands;
                                self.apply_lyric_candidate(chosen_idx, false);
                            } else {
                                self.vm.lyrics.clear();
                                self.vm.lyric_candidates.clear();
                                self.vm.lyric_translations.clear();
                                self.vm.lyric_active_idx = None;
                                self.sync_lyric_pill_width();
                            }
                            self.paint();
                        }
                    }
                    BgEvent::LyricTranslations(track_key, cand_idx, trs) => {
                        if track_key == self.last_lyric_track && cand_idx == self.vm.lyric_candidate_idx {
                            self.vm.lyric_translating = false;
                            if trs.len() == self.vm.lyrics.len() {
                                self.vm.lyric_translations = trs;
                                self.sync_lyric_pill_width();
                                self.renderer.invalidate_compact();
                                self.renderer.invalidate_expanded();
                                self.paint();
                            }
                        }
                    }
                    BgEvent::PcNotifications(access, items) => {
                        self.notif_poll_busy = false;
                        let denied = access == crate::win_notif::PcNotifAccess::Denied;
                        if self.vm.pc_notif_access_denied != denied {
                            self.vm.pc_notif_access_denied = denied;
                            if self.vm.expanded && self.vm.active_tab == Tab::Notifications {
                                self.renderer.invalidate_expanded();
                                self.paint();
                            }
                        }
                        if self.vm.config.mirror_pc_notifications {
                            let suppress_banner = self.hidden_for_fullscreen
                                || crate::win_system::are_popups_suppressed();
                            for item in items {
                                if item.silent_only || suppress_banner {
                                    self.push_notification(&item.badge, &item.sender, &item.body, "pc");
                                } else {
                                    self.show_toast(&item.badge, &item.sender, &item.body);
                                }
                            }
                        }
                    }
                    BgEvent::UpdateChecked(res) => {
                        match res {
                            Ok(info) => {
                                {
                                    *self.app.last_update.lock().unwrap() = Some(info.clone());
                                }
                                if info.update_available {
                                    self.latest_release = Some(info.clone());
                                    self.vm.update_status = UpdateStatus::Available(info.clone());
                                    self.push_update_notification(&info);
                                } else {
                                    self.latest_release = None;
                                    self.vm.update_status = UpdateStatus::UpToDate;
                                }
                            }
                            Err(e) => {
                                self.vm.update_status = UpdateStatus::Error(e);
                            }
                        }
                        self.paint();
                    }
                    BgEvent::AutoUpdateChecked(res) => match res {
                        Ok(info) => {
                            self.auto_update_retry_count = 0;
                            unsafe { SetTimer(self.hwnd, TIMER_AUTO_UPDATE, 14_400_000, None) };
                            {
                                *self.app.last_update.lock().unwrap() = Some(info.clone());
                            }
                            if info.update_available {
                                self.latest_release = Some(info.clone());
                                self.vm.update_status = UpdateStatus::Available(info.clone());
                                self.push_update_notification(&info);
                                let snooze_ok = now_unix_epoch() >= self.vm.config.snoozed_update_until;
                                if !self.vm.config.silent
                                    && snooze_ok
                                    && self.vm.config.dismissed_update_version != info.latest_version
                                    && self.vm.update_banner.is_none()
                                {
                                    let banner = UpdateBannerState {
                                        version: info.latest_version,
                                        current_version: info.current_version,
                                        notes: info.notes,
                                        downloading: None,
                                        can_install: info.asset_url.is_some(),
                                    };
                                    self.pending_update_banner = Some(banner);
                                    self.maybe_reveal_pending_update();
                                }
                            } else {
                                self.latest_release = None;
                                if matches!(self.vm.update_status, UpdateStatus::Idle | UpdateStatus::Checking) {
                                    self.vm.update_status = UpdateStatus::UpToDate;
                                }
                            }
                            if self.vm.expanded {
                                self.paint();
                            }
                        }
                        Err(_) => {
                            // Retry quickly on Windows boot before Wi-Fi is connected (+45s, then +3m)
                            if self.auto_update_retry_count == 0 {
                                self.auto_update_retry_count = 1;
                                unsafe { SetTimer(self.hwnd, TIMER_AUTO_UPDATE, 45_000, None) };
                            } else if self.auto_update_retry_count == 1 {
                                self.auto_update_retry_count = 2;
                                unsafe { SetTimer(self.hwnd, TIMER_AUTO_UPDATE, 180_000, None) };
                            } else {
                                unsafe { SetTimer(self.hwnd, TIMER_AUTO_UPDATE, 14_400_000, None) };
                            }
                        }
                    },
                    BgEvent::UpdateProgress(pct) => {
                        self.vm.update_status = UpdateStatus::Downloading(pct);
                        if let Some(ref mut banner) = self.vm.update_banner {
                            banner.downloading = Some(pct);
                            self.renderer.invalidate_overlay();
                        }
                        self.paint();
                    }
                    BgEvent::UpdateFinished(res) => match res {
                        Ok(_) => {
                            unsafe { DestroyWindow(self.hwnd) };
                        }
                        Err(e) => {
                            self.vm.update_banner = None;
                            self.vm.update_status = UpdateStatus::Error(e);
                            self.paint();
                        }
                    },
                    BgEvent::DirectApReady(res) => {
                        self.vm.direct_starting = false;
                        match res {
                            Ok(info) => {
                                self.vm.selected_ip = Some(info.ip.clone());
                                self.vm.direct_ap = Some(info);
                                self.vm.direct_qr_step = 0;
                                self.sync_library_from_shared(false);
                                self.rebuild_qr();
                                let en = self.vm.config.is_en();
                                self.show_notice(if en {
                                    "Direct Offline AP active! Scan Wi-Fi QR first."
                                } else {
                                    "Direct Offline aktif! Scan QR Wi-Fi dulu dari kamera HP."
                                });
                            }
                            Err(err) => {
                                self.show_notice(err);
                            }
                        }
                        self.paint();
                    }
                    BgEvent::PingDone(res) => {
                        self.vm.ping_status = match res {
                            Ok(ms) => PingStatus::Ok(ms),
                            Err(e) => PingStatus::Err(e),
                        };
                        self.paint();
                    }
                    BgEvent::VoiceInstallProgress(pct, stage) => {
                        self.vm.voice_state = VoiceUiState::Installing { pct, stage };
                        self.renderer.invalidate_all();
                        self.paint_frame();
                    }
                    BgEvent::VoiceInstallDone(res) => {
                        let en = self.vm.config.is_en();
                        match res {
                            Ok(()) => {
                                self.vm.voice_ai_ready = true;
                                self.vm.voice_state = VoiceUiState::Idle;
                                self.show_toast(
                                    "L",
                                    if en { "Local Voice AI Ready" } else { "AI Suara Lokal Siap" },
                                    if en {
                                        "Press Alt+Shift+Space anywhere to dictate."
                                    } else {
                                        "Tekan Alt+Shift+Space kapan saja untuk ketik suara."
                                    },
                                );
                            }
                            Err(e) => {
                                self.vm.voice_ai_ready = is_local_ai_ready(&self.app.directory);
                                self.vm.voice_state = VoiceUiState::Error(e.clone());
                                self.show_toast("L", "Voice AI", &e);
                            }
                        }
                        self.paint();
                    }
                    BgEvent::VoiceTranscribed(res) => {
                        let en = self.vm.config.is_en();
                        match res {
                            Ok(text) if !text.trim().is_empty() => {
                                self.vm.voice_state = VoiceUiState::Idle;
                                self.vm.voice_last_text = Some(text.clone());
                                self.vm.voice_history.retain(|v| v != &text);
                                self.vm.voice_history.insert(0, text.clone());
                                self.vm.voice_history.truncate(10);
                                let capped: String = text.chars().take(4000).collect();
                                self.vm.clips.retain(|c| c != &capped);
                                self.vm.clips.insert(0, capped);
                                self.vm.clips.truncate(200);
                                if let Ok(s) = serde_json::to_string(&self.vm.clips) {
                                    let tmp = self.app.directory.join(format!("clips.{}.next", uuid::Uuid::new_v4().simple()));
                                    if std::fs::write(&tmp, s).is_ok() {
                                        let _ = std::fs::rename(&tmp, self.app.directory.join("clips.json"));
                                    }
                                }
                                if clipboard_set_text(&text) {
                                    std::thread::sleep(Duration::from_millis(35));
                                    send_ctrl_v();
                                }
                                self.show_toast(
                                    "AI",
                                    if en { "Voice Typed" } else { "Ketik Suara" },
                                    &text,
                                );
                            }
                            Ok(_) => {
                                self.vm.voice_state = VoiceUiState::Idle;
                                self.show_toast(
                                    "L",
                                    "Voice Type",
                                    if en { "No speech detected." } else { "Suara tidak terdeteksi." },
                                );
                            }
                            Err(e) => {
                                self.vm.voice_state = VoiceUiState::Error(e.clone());
                                self.show_toast("L", "Voice Type", &e);
                            }
                        }
                        self.renderer.invalidate_all();
                        self.ensure_anim_timer(true);
                        self.paint();
                    }
                    BgEvent::ConvertDone(res) => {
                        let en = self.vm.config.is_en();
                        self.vm.convert_busy = false;
                        match res {
                            Ok(info) => {
                                let msg = if en { info.summary_en } else { info.summary_id };
                                self.vm.convert_status = msg.clone();
                                self.vm.convert_out_dir = Some(info.output_dir);
                                self.show_notice(&msg);
                            }
                            Err(e) => {
                                self.vm.convert_status = e.clone();
                                self.vm.convert_out_dir = None;
                                self.show_notice(&e);
                            }
                        }
                        self.renderer.invalidate_expanded();
                        self.paint();
                    }
                    BgEvent::AiDone(seq, res) => {
                        if seq != self.ai_req_seq {
                            continue;
                        }
                        self.vm.ai_busy = false;
                        self.vm.ai_scroll = 0.0;
                        match res {
                            Ok(ans) => {
                                self.vm.ai_messages.push((false, ans));
                                if self.vm.ai_messages.len() > 40 {
                                    let drop_n = self.vm.ai_messages.len() - 40;
                                    self.vm.ai_messages.drain(0..drop_n);
                                }
                                self.vm.ai_error.clear();
                            }
                            Err(e) => {
                                self.vm.ai_error = e;
                            }
                        }
                        self.renderer.invalidate_expanded();
                        self.paint();
                    }
                }
            }
        }

        fn refresh_downloads(&mut self, notify_finish: bool) -> bool {
            let now = Instant::now();
            let dt = now.duration_since(self.prev_dl_time).as_secs_f64().max(0.2);
            let mut list = Vec::new();
            let mut next_map = HashMap::new();
            let mut dl_dir = None;
            if let Some(profile) = std::env::var_os("USERPROFILE") {
                let dir = PathBuf::from(profile).join("Downloads");
                if let Ok(entries) = std::fs::read_dir(&dir) {
                    for entry in entries.flatten() {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        if name.ends_with(".part") || name.ends_with(".crdownload") {
                            if let Ok(meta) = entry.metadata() {
                                if meta.is_file() {
                                    let bytes = meta.len();
                                    let prev_b = self.prev_dl_sizes.get(&name).copied();
                                    let age_secs = meta
                                        .modified()
                                        .ok()
                                        .and_then(|m| m.elapsed().ok())
                                        .map(|d| d.as_secs());
                                    if is_active_download_file(&name, bytes, prev_b, age_secs) {
                                        let speed_bps = prev_b
                                            .map(|prev| bytes.saturating_sub(prev) as f64 / dt)
                                            .unwrap_or(0.0)
                                            as u64;
                                        next_map.insert(name.clone(), bytes);
                                        list.push(DownloadView {
                                            name,
                                            bytes,
                                            speed_bps,
                                        });
                                    }
                                }
                            }
                        }
                        if list.len() >= 12 {
                            break;
                        }
                    }
                }
                dl_dir = Some(dir);
            }

            let cur_names: Vec<String> = list.iter().map(|d| d.name.clone()).collect();
            let mut finished_name: Option<String> = None;
            if notify_finish && !self.active_dl_names.is_empty() {
                for prev in &self.active_dl_names {
                    if !cur_names.contains(prev) {
                        let clean = prev
                            .trim_end_matches(".crdownload")
                            .trim_end_matches(".part");
                        if dl_dir.as_ref().is_some_and(|d| d.join(clean).is_file()) {
                            finished_name = Some(clean.to_string());
                            break;
                        }
                    }
                }
            }
            let changed = self.vm.downloads.len() != list.len()
                || !list.is_empty()
                || finished_name.is_some();
            self.active_dl_names = cur_names;
            self.prev_dl_sizes = next_map;
            self.prev_dl_time = now;
            self.vm.downloads = list;
            if let Some(done) = finished_name {
                let en = self.vm.config.is_en();
                self.show_toast(
                    "DL",
                    if en { "Download Complete" } else { "Unduhan Selesai" },
                    &done,
                );
            }
            changed
        }

        fn ensure_topmost(&self) {
            if self.hidden_for_fullscreen || self.dialog_open {
                return;
            }
            unsafe {
                let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                if IsWindowVisible(self.hwnd) == 0 {
                    flags |= SWP_SHOWWINDOW;
                }
                SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
            }
        }

        fn sync_fullscreen_and_zorder(&mut self) -> bool {
            if self.vm.config.fullscreen_auto_hide
                && !self.vm.expanded
                && !self.dialog_open
                && !self.vm.voice_is_active()
            {
                let fs = is_fullscreen_app_active(self.hwnd, Some(self.target_monitor));
                if fs != self.hidden_for_fullscreen {
                    self.hidden_for_fullscreen = fs;
                    unsafe {
                        ShowWindow(self.hwnd, if fs { SW_HIDE } else { SW_SHOWNOACTIVATE });
                    }
                    if fs {
                        self.ensure_anim_timer(false);
                        return true;
                    }
                    self.ensure_topmost();
                    if self.vm.media.playing
                        || self.vm.config.glass_theme != "obsidian"
                        || self.voice_recorder.is_some()
                    {
                        self.last_anim = Instant::now();
                        self.ensure_anim_timer(true);
                    }
                    self.paint();
                } else if !fs {
                    self.ensure_topmost();
                }
            } else if self.hidden_for_fullscreen {
                self.hidden_for_fullscreen = false;
                unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
                self.ensure_topmost();
                self.paint();
            } else {
                self.ensure_topmost();
            }
            self.hidden_for_fullscreen
        }

        fn on_second_tick(&mut self) {
            self.poll_tick = self.poll_tick.wrapping_add(1);
            let now = Instant::now();

            // Boot race-condition resilience: retry tray icon registration if Explorer was still starting
            if !self.tray_added {
                let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
                self.add_tray_icon(hinst);
            }
            // Startup grace period: keep asserting topmost and monitor placement during Windows login fade-in
            if self.poll_tick <= 15 && !self.hidden_for_fullscreen {
                self.refresh_target_monitor(false);
                self.ensure_topmost();
            }

            if self.voice_recorder.is_some()
                && self
                    .voice_started_at
                    .is_some_and(|t| t.elapsed() >= Duration::from_secs(60))
            {
                self.toggle_voice_type();
            }

            let hidden_fs = self.sync_fullscreen_and_zorder();

            // Follow-cursor multi-monitor tracking (only while visible & collapsed so clicks never jump)
            if !hidden_fs
                && self.vm.config.monitor_mode == "cursor"
                && !self.vm.expanded
                && !self.vm.hovered_capsule
                && !self.vm.has_overlay()
            {
                self.refresh_target_monitor(false);
            }

            let mut need_paint = false;
            if self.toast_until.is_some_and(|u| now >= u) {
                self.toast_until = None;
                self.vm.toast = None;
                if !hidden_fs {
                    self.ensure_anim_timer(true);
                }
                need_paint = true;
            }
            if self.hud_until.is_some_and(|u| now >= u) {
                self.hud_until = None;
                self.vm.hud = None;
                self.renderer.invalidate_compact();
                if !hidden_fs {
                    self.ensure_anim_timer(true);
                }
                need_paint = true;
            }
            if self.power_confirm_until.is_some_and(|u| now >= u) {
                self.power_confirm_until = None;
                self.vm.pending_power_confirm = None;
                need_paint = true;
            }
            if self.notice_until.is_some_and(|u| now >= u) {
                self.notice_until = None;
                self.vm.notice = None;
                need_paint = true;
            }
            self.check_charger_event();

            // Always advance Focus Pomodoro timer even while hidden behind a fullscreen app/video
            if self.vm.timer_running {
                if self.vm.timer_seconds > 1 {
                    self.vm.timer_seconds -= 1;
                } else if !self.vm.timer_is_break && self.vm.config.auto_break {
                    self.vm.timer_is_break = true;
                    self.vm.timer_seconds = 300;
                    let (t, b) = if self.vm.config.is_en() {
                        ("Focus Complete", "Take a 5-minute break.")
                    } else {
                        ("Pomodoro Selesai", "Sesi fokus selesai. Waktunya jeda 5 menit.")
                    };
                    self.show_toast("L", t, b);
                } else {
                    self.vm.timer_running = false;
                    let was_break = self.vm.timer_is_break;
                    self.vm.timer_is_break = false;
                    self.vm.timer_seconds = self.vm.config.focus_minutes.max(1) * 60;
                    let (t, b) = if self.vm.config.is_en() {
                        (
                            if was_break { "Break Done" } else { "Focus Complete" },
                            "Ready for your next session.",
                        )
                    } else {
                        (
                            if was_break { "Jeda Selesai" } else { "Sesi Fokus Selesai" },
                            "Mulai sesi berikutnya kapan saja.",
                        )
                    };
                    self.show_toast("L", t, b);
                }
                need_paint = true;
            }

            self.sync_library_from_shared(true);
            self.drain_agent_queue();

            if hidden_fs {
                let _ = self.refresh_clock_label();
                return;
            }

            let notif_interval = if self.vm.pc_notif_access_denied { 30 } else { 2 };
            if self.poll_tick % notif_interval == 0
                && self.vm.config.mirror_pc_notifications
                && !self.notif_poll_busy
            {
                let tx = self.bg_tx.clone();
                let hwnd_raw = self.hwnd as usize;
                if crate::win_notif::request_pc_notifications(move |access, items| {
                    let _ = tx.send(BgEvent::PcNotifications(access, items));
                    unsafe { PostMessageW(hwnd_raw as HWND, WM_BG_EVENT, 0, 0) };
                }) {
                    self.notif_poll_busy = true;
                }
            }
            if self.poll_tick % 2 == 0 {
                let had_dl = !self.vm.downloads.is_empty();
                if self.refresh_downloads(true) {
                    if had_dl != !self.vm.downloads.is_empty() {
                        self.ensure_anim_timer(true);
                    }
                    need_paint = true;
                }
                let next_priv = query_privacy_usage();
                if next_priv != self.vm.privacy {
                    self.vm.privacy = next_priv;
                    self.ensure_anim_timer(true);
                    need_paint = true;
                }
                if let Some(cur_dev) = win_audio::current_default_audio_output() {
                    if self.last_audio_device_id.as_deref() != Some(cur_dev.id.as_str()) {
                        let had_prev = self.last_audio_device_id.is_some();
                        self.last_audio_device_id = Some(cur_dev.id.clone());
                        if self.vm.expanded && self.vm.active_tab == Tab::Controls && self.vm.control_sub == 1 {
                            self.vm.audio_outputs = win_audio::list_audio_outputs();
                            need_paint = true;
                        }
                        if had_prev && self.vm.config.hud_osd && !self.vm.expanded {
                            self.show_hud(
                                HudKind::AudioDevice {
                                    name: cur_dev.name,
                                    battery_pct: cur_dev.battery_pct,
                                    is_bluetooth: cur_dev.is_bluetooth,
                                },
                                2800,
                            );
                        }
                    }
                }
            }

            if self.refresh_clock_label() {
                if !self.vm.expanded && !self.vm.has_compact_activity() {
                    need_paint = true;
                }
            }

            let media_interval = if self.vm.media.playing {
                2
            } else if self.vm.expanded {
                2
            } else {
                4
            };
            if self.poll_tick % media_interval == 0 {
                self.spawn_media_poll();
            }
            if (self.vm.expanded && self.poll_tick % 2 == 0)
                || (self.vm.config.show_sys_pill && self.poll_tick % 2 == 0)
            {
                self.refresh_telemetry();
                need_paint = true;
            }
            if !self.vm.expanded
                && !self.vm.hovered_capsule
                && !self.vm.pressed_capsule
                && !self.vm.has_overlay()
                && self.last_trim.elapsed() >= Duration::from_secs(6)
            {
                self.last_trim = Instant::now();
                if self.vm.media.playing {
                    self.renderer.drop_inactive_caches();
                    if memory_metrics().working_set_mb > 3.5 {
                        trim_working_set();
                    }
                } else if self.is_spring_settled() {
                    self.renderer.compact_buffers();
                    if memory_metrics().working_set_mb > 2.5 {
                        trim_working_set();
                    }
                }
            }

            // Watchdog: never allow an unpinned expanded popup to stay stuck when cursor leaves
            let grace_active = self.open_grace_until.is_some_and(|u| now < u);
            if self.vm.expanded
                && !self.vm.pinned
                && !grace_active
                && !self.dialog_open
                && self.vm.focused_field.is_none()
                && self.scrub_drag.is_none()
                && self.pending_file_drag.is_none()
                && self.expanded_at.elapsed() >= Duration::from_millis(800)
                && !self.is_cursor_near_capsule(10.0)
            {
                self.tracking_mouse = false;
                self.vm.hovered_capsule = false;
                self.vm.pressed_capsule = false;
                self.vm.hover_pos = None;
                self.last_hovered_hit = None;
                self.set_expanded(false);
                return;
            }

            if need_paint {
                if self.vm.expanded {
                    self.renderer.invalidate_expanded();
                } else {
                    self.renderer.invalidate_compact();
                }
                self.paint_frame();
            }
        }

        fn on_anim_tick(&mut self) {
            let now = Instant::now();
            let raw_dt = now.duration_since(self.last_anim).as_secs_f32();
            if raw_dt < 0.0015 {
                return;
            }
            let total_dt = raw_dt.clamp(0.0015, 0.050);
            self.last_anim = now;

            let was_settled = self.is_spring_settled();

            let (tw, th) = self.vm.target_size();
            let ty = self.vm.target_y();
            let tr = if self.vm.expanded {
                self.vm.expanded_size().2
            } else if self.vm.has_overlay() {
                self.vm.overlay_size().2
            } else {
                (th * 0.5).min(22.0)
            };

            let micro_move = !self.vm.expanded
                && !self.vm.has_overlay()
                && (th - self.vm.cur_h).abs() < 12.0
                && (tw - self.vm.cur_w).abs() < 32.0;
            let compact_stretch = !self.vm.expanded
                && !self.vm.has_overlay()
                && (th - self.vm.cur_h).abs() < 12.0;
            // Unified Apple SwiftUI spring physics (synchronized across W, H, R, Y so morph never wobbles)
            let ((kw, dw), (kh, dh), (kr, dr), (ky, dy)) = if micro_move {
                ((520.0f32, 39.0f32), (520.0, 39.0), (520.0, 39.0), (520.0, 39.0))
            } else if compact_stretch {
                ((420.0, 33.5), (420.0, 33.5), (420.0, 33.5), (420.0, 33.5))
            } else if self.vm.expanded && (tw > self.vm.cur_w + 8.0 || th > self.vm.cur_h + 8.0) {
                // Apple Dynamic Island expand: response ~0.30s, dampingFraction ~0.80
                ((438.0, 33.5), (438.0, 33.5), (438.0, 33.5), (438.0, 33.5))
            } else if self.vm.expanded {
                // Tab switch resize: smooth critically-balanced settle
                ((460.0, 36.5), (460.0, 36.5), (460.0, 36.5), (460.0, 36.5))
            } else if self.vm.has_overlay() {
                ((450.0, 34.5), (450.0, 34.5), (450.0, 34.5), (450.0, 34.5))
            } else {
                // Crisp Apple collapse: response ~0.26s, dampingFraction ~0.88 (zero drag, zero bounce)
                ((584.0, 42.5), (584.0, 42.5), (584.0, 42.5), (584.0, 42.5))
            };

            let steps = ((total_dt / 0.002).ceil() as usize).clamp(1, 22);
            let sub_dt = total_dt / steps as f32;
            for _ in 0..steps {
                let aw = (tw - self.vm.cur_w) * kw - self.vel_w * dw;
                let ah = (th - self.vm.cur_h) * kh - self.vel_h * dh;
                let ar = (tr - self.vm.cur_r) * kr - self.vel_r * dr;
                let ay = (ty - self.vm.cur_y) * ky - self.vel_y * dy;
                self.vel_w += aw * sub_dt;
                self.vel_h += ah * sub_dt;
                self.vel_r += ar * sub_dt;
                self.vel_y += ay * sub_dt;
                self.vm.cur_w = (self.vm.cur_w + self.vel_w * sub_dt).max(48.0);
                self.vm.cur_h = (self.vm.cur_h + self.vel_h * sub_dt).max(9.0);
                self.vm.cur_r = (self.vm.cur_r + self.vel_r * sub_dt)
                    .clamp(4.0, (self.vm.cur_h * 0.5).max(4.0));
                self.vm.cur_y = (self.vm.cur_y + self.vel_y * sub_dt).clamp(0.0, 6.0);
            }

            if self.vm.tab_anim < 1.0 {
                self.vm.tab_anim = (self.vm.tab_anim + total_dt * 4.4).min(1.0);
            }

            let settled = self.is_spring_settled();
            if settled {
                self.vm.cur_w = tw;
                self.vm.cur_h = th;
                self.vm.cur_r = tr;
                self.vm.cur_y = ty;
                self.vm.tab_anim = 1.0;
                self.vel_w = 0.0;
                self.vel_h = 0.0;
                self.vel_r = 0.0;
                self.vel_y = 0.0;
            }

            let recording_voice = self.voice_recorder.is_some();
            let animating_media = self.vm.media.available
                && self.vm.media.playing
                && !self.hidden_for_fullscreen;
            let mut eq_due = false;
            if recording_voice {
                self.vm.eq_phase += total_dt * 5.2;
                let elapsed = self
                    .voice_started_at
                    .map(|t| t.elapsed().as_secs_f32())
                    .unwrap_or(0.0);
                let lvl = self
                    .voice_recorder
                    .as_ref()
                    .map(|r| r.current_level())
                    .unwrap_or(0.0);
                self.vm.voice_state = VoiceUiState::Recording {
                    elapsed_sec: elapsed,
                    level: lvl,
                };
                if now.duration_since(self.last_eq_paint) >= Duration::from_millis(16) {
                    self.last_eq_paint = now;
                    eq_due = true;
                    self.renderer.invalidate_compact();
                }
            }
            if animating_media {
                self.vm.eq_phase += total_dt * 5.2;
                self.vm.media.position = self.media_clock.position(now, self.vm.media.duration);
                let prev_lyric_idx = self.vm.lyric_active_idx;
                let lyric_sliding = self.vm.advance_lyric_anim(total_dt);
                if self.vm.lyric_active_idx != prev_lyric_idx
                    || (!self.vm.lyrics.is_empty() && self.vm.lyric_wait_info().is_some())
                {
                    self.sync_lyric_pill_width();
                }
                let is_expand_collapse_morph = (self.vm.expanded && (self.vm.cur_h - self.vm.expanded_size().1).abs() > 4.0)
                    || (!self.vm.expanded && self.vm.cur_h > LYRIC_PILL_TR_H + 6.0);
                // Lock media equalizer, lyric slide, and theme aura 1:1 to native DWM VSync (zero beat-frequency judder)
                if !is_expand_collapse_morph {
                    eq_due = true;
                    if self.vm.expanded && self.vm.active_tab == Tab::Music {
                        self.renderer.invalidate_expanded();
                    } else if !self.vm.expanded && (lyric_sliding || !self.vm.lyrics.is_empty() || now.duration_since(self.last_eq_paint) >= Duration::from_millis(16)) {
                        self.last_eq_paint = now;
                        self.renderer.invalidate_compact();
                    }
                }
            }
            let accent_animating = self.vm.advance_accent_anim(total_dt);
            if accent_animating {
                eq_due = true;
                if self.vm.expanded && self.vm.active_tab == Tab::Music {
                    self.renderer.invalidate_expanded();
                } else if !self.vm.expanded {
                    self.renderer.invalidate_compact();
                }
            }
            let animating_theme = !self.hidden_for_fullscreen
                && !self.vm.is_mini_compact()
                && self.vm.config.glass_theme != "obsidian"
                && !animating_media
                && !recording_voice;
            if animating_theme {
                self.vm.eq_phase += total_dt * 2.6;
                // On 200%+ HiDPI (3K/4K), pace idle theme shimmer to ~30 Hz so DWM layered blits stay silky smooth
                if self.dpi_scale < 1.75 || now.duration_since(self.last_eq_paint) >= Duration::from_millis(32) {
                    self.last_eq_paint = now;
                    eq_due = true;
                }
            }

            let mut shrunk_mini = false;
            if settled
                && !self.vm.expanded
                && !self.vm.hovered_capsule
                && !self.vm.pressed_capsule
                && !self.vm.has_overlay()
            {
                if self.vm.is_mini_compact() {
                    if self.keep_full_canvas {
                        self.keep_full_canvas = false;
                        shrunk_mini = true;
                    }
                } else if self.keep_full_canvas && !self.trim_scheduled {
                    self.trim_scheduled = true;
                    unsafe { SetTimer(self.hwnd, TIMER_TRIM, 900, None) };
                }
            }

            if !was_settled || !settled || eq_due || shrunk_mini {
                self.paint_frame();
            }

            if settled && !animating_media && !recording_voice && !animating_theme && !accent_animating {
                self.ensure_anim_timer(false);
            }
        }

        fn is_spring_settled(&self) -> bool {
            let (tw, th) = self.vm.target_size();
            let ty = self.vm.target_y();
            let tr = if self.vm.expanded {
                self.vm.expanded_size().2
            } else if self.vm.has_overlay() {
                self.vm.overlay_size().2
            } else {
                (th * 0.5).min(22.0)
            };
            (tw - self.vm.cur_w).abs() < 0.08
                && (th - self.vm.cur_h).abs() < 0.08
                && (tr - self.vm.cur_r).abs() < 0.08
                && (ty - self.vm.cur_y).abs() < 0.05
                && self.vel_w.abs() < 0.25
                && self.vel_h.abs() < 0.25
                && self.vel_r.abs() < 0.25
                && self.vel_y.abs() < 0.15
                && self.vm.tab_anim >= 0.999
        }

        fn paint(&mut self) {
            self.renderer.invalidate_all();
            self.paint_frame();
        }

        fn paint_frame(&mut self) {
            if self.hwnd.is_null() || self.hidden_for_fullscreen {
                return;
            }
            let mini_only = self.vm.is_mini_compact()
                && self.vm.cur_w <= MINI_ACTIVE_W + 24.0
                && self.vm.cur_h <= MINI_ACTIVE_H + 10.0;
            let full_canvas = !mini_only
                && (self.vm.expanded
                    || self.vm.hovered_capsule
                    || self.vm.pressed_capsule
                    || self.vm.has_overlay()
                    || self.vm.cur_h > LYRIC_PILL_TR_H + 6.0
                    || self.keep_full_canvas);
            if full_canvas {
                self.keep_full_canvas = true;
            }
            let canvas_mode = if full_canvas {
                CanvasMode::Full
            } else if !mini_only
                && ((self.vm.media.playing && !self.vm.lyrics.is_empty()) || !self.is_spring_settled())
            {
                CanvasMode::LyricsStrip
            } else {
                CanvasMode::Compact
            };
            let prev_canvas_mode = self.last_canvas_mode;
            let (log_w, log_h) = IslandRenderer::canvas_size(&self.vm, canvas_mode);
            self.last_canvas_mode = canvas_mode;
            let win_dpi = unsafe { GetDpiForWindow(self.hwnd) };
            if win_dpi >= 72 {
                let actual_scale = (win_dpi as f32 / 96.0).clamp(0.75, 4.0);
                if (actual_scale - self.dpi_scale).abs() > 0.02 {
                    self.dpi_scale = actual_scale;
                    self.renderer.invalidate_all();
                }
            }
            let px_w = (((log_w * self.dpi_scale).round() as i32).max(16) + 1) & !1;
            let px_h = ((log_h * self.dpi_scale).round() as i32).max(16);

            unsafe {
                let screen_dc = GetDC(std::ptr::null_mut());
                if self.dib_dc.is_null() || self.dib_bmp.is_null() || self.dib_w != px_w || self.dib_h != px_h {
                    if !self.dib_dc.is_null() {
                        DeleteDC(self.dib_dc);
                        self.dib_dc = std::ptr::null_mut();
                    }
                    if !self.dib_bmp.is_null() {
                        DeleteObject(self.dib_bmp);
                        self.dib_bmp = std::ptr::null_mut();
                    }
                    self.dib_bits = std::ptr::null_mut();
                    self.dib_w = 0;
                    self.dib_h = 0;
                    self.renderer.reset_dirty_rect();

                    let mem_dc = CreateCompatibleDC(screen_dc);
                    if mem_dc.is_null() {
                        ReleaseDC(std::ptr::null_mut(), screen_dc);
                        return;
                    }
                    let bmi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: px_w,
                            biHeight: -px_h,
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB,
                            biSizeImage: 0,
                            biXPelsPerMeter: 0,
                            biYPelsPerMeter: 0,
                            biClrUsed: 0,
                            biClrImportant: 0,
                        },
                        bmiColors: [std::mem::zeroed()],
                    };
                    let mut bits: *mut c_void = std::ptr::null_mut();
                    let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                    if !dib.is_null() && !bits.is_null() {
                        SelectObject(mem_dc, dib);
                        self.dib_dc = mem_dc;
                        self.dib_bmp = dib;
                        self.dib_bits = bits as *mut u8;
                        self.dib_w = px_w;
                        self.dib_h = px_h;
                    } else {
                        DeleteDC(mem_dc);
                        ReleaseDC(std::ptr::null_mut(), screen_dc);
                        return;
                    }
                }

                let byte_len = (px_w as usize) * (px_h as usize) * 4;
                let dst = std::slice::from_raw_parts_mut(self.dib_bits, byte_len);
                self.renderer.compose_apple_frame_bgra(
                    &self.vm,
                    self.dpi_scale,
                    canvas_mode,
                    dst,
                    px_w as u32,
                    px_h as u32,
                    &mut self.hits,
                );

                let mon = self.target_monitor;
                let dst_pt = POINT {
                    x: mon.left + (mon.width() - px_w) / 2,
                    y: mon.top,
                };
                if prev_canvas_mode != canvas_mode && self.vm.hover_pos.is_some() {
                    let mut pt = POINT { x: 0, y: 0 };
                    if GetCursorPos(&mut pt) != 0 {
                        self.vm.hover_pos = Some((
                            (pt.x - dst_pt.x) as f32 / self.dpi_scale,
                            (pt.y - dst_pt.y) as f32 / self.dpi_scale,
                        ));
                    }
                }
                let sz = SIZE { cx: px_w, cy: px_h };
                let src_pt = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                UpdateLayeredWindow(
                    self.hwnd,
                    screen_dc,
                    &dst_pt,
                    &sz,
                    self.dib_dc,
                    &src_pt,
                    0,
                    &blend,
                    ULW_ALPHA,
                );
                ReleaseDC(std::ptr::null_mut(), screen_dc);
            }
        }

        fn is_inside_capsule(&self, lx: f32, ly: f32) -> bool {
            let (cx, cy, cw, ch) = IslandRenderer::capsule_rect(&self.vm, self.last_canvas_mode);
            let pad_b = if self.vm.is_mini_compact() { 2.0 } else { 0.0 };
            lx >= cx && lx <= cx + cw && ly >= cy && ly <= cy + ch + pad_b
        }

        fn is_cursor_near_capsule(&self, pad: f32) -> bool {
            let mut pt = POINT { x: 0, y: 0 };
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            unsafe {
                if GetCursorPos(&mut pt) == 0 || GetWindowRect(self.hwnd, &mut rc) == 0 {
                    return false;
                }
            }
            let lx = (pt.x - rc.left) as f32 / self.dpi_scale;
            let ly = (pt.y - rc.top) as f32 / self.dpi_scale;
            let (cx, cy, cw, ch) = IslandRenderer::capsule_rect(&self.vm, self.last_canvas_mode);
            lx >= cx - pad && lx <= cx + cw + pad && ly >= cy - pad && ly <= cy + ch + pad
        }

        fn sync_lyric_pill_width(&mut self) {
            let next_w = if let Some((_, rem_s)) = self.vm.lyric_wait_info() {
                if rem_s <= 5.0 {
                    216.0
                } else {
                    ACTIVE_W
                }
            } else if let Some((_, txt, _)) = self.vm.current_lyric_info() {
                let text = txt.to_string();
                let mut w_main = self.renderer.measure_lyric_pill_w(&text, self.dpi_scale);
                if let Some(tr) = self.vm.current_lyric_translation() {
                    let w_tr = self.renderer.measure_lyric_pill_w(tr, self.dpi_scale);
                    w_main = w_main.max(w_tr);
                }
                w_main
            } else {
                ACTIVE_W
            };
            if (self.vm.lyric_pill_w - next_w).abs() > 1.0 {
                self.vm.lyric_pill_w = next_w;
                self.renderer.invalidate_compact();
                self.ensure_anim_timer(true);
            }
        }

        fn handle_action(&mut self, action: Action) {
            let en = self.vm.config.is_en();
            match action {
                Action::SelectTab(tab) => {
                    if self.vm.active_tab != tab {
                        self.vm.active_tab = tab;
                        self.vm.scroll_y = 0.0;
                        self.vm.focused_field = None;
                        self.set_keyboard_active(false);
                        self.vm.tab_anim = 0.0;
                        if tab == Tab::Notifications {
                            self.vm.unread_notifications = 0;
                        }
                        if tab == Tab::Music {
                            self.spawn_media_poll();
                        }
                        self.renderer.invalidate_expanded();
                        self.renderer
                            .warm_expanded_cache(&self.vm, self.dpi_scale, CanvasMode::Full);
                        self.paint_frame();
                        self.last_anim = Instant::now();
                        self.ensure_anim_timer(true);
                    }
                    return;
                }
                Action::TogglePin => self.vm.pinned = !self.vm.pinned,
                Action::Collapse => self.set_expanded(false),
                Action::OpenWebApp => {
                    crate::app_win::open_or_focus(self.app.clone());
                }
                Action::ClearNotifications => {
                    self.vm.notifications.clear();
                    self.vm.unread_notifications = 0;
                    self.renderer.invalidate_expanded();
                }
                Action::DismissToast => {
                    self.vm.toast = None;
                    self.toast_until = None;
                    self.ensure_anim_timer(true);
                }
                Action::CopyToast => {
                    if let Some(t) = &self.vm.toast {
                        clipboard_set_text(&t.copy_text);
                    }
                    self.vm.toast = None;
                    self.toast_until = None;
                    self.ensure_anim_timer(true);
                }
                Action::SetFocusPreset(m) => {
                    self.vm.timer_running = false;
                    self.vm.timer_is_break = false;
                    self.vm.editing_custom_focus = false;
                    self.vm.focused_field = None;
                    self.set_keyboard_active(false);
                    self.vm.config.focus_minutes = m;
                    self.vm.custom_focus_text = m.to_string();
                    self.vm.timer_seconds = m * 60;
                    self.save_config();
                }
                Action::FocusCustomField => {
                    self.vm.editing_custom_focus = true;
                    self.vm.focused_field = Some(TextFieldId::FocusCustom);
                    self.set_keyboard_active(true);
                }
                Action::ApplyCustomFocus => {
                    if let Ok(val) = self.vm.custom_focus_text.trim().parse::<i32>() {
                        if (1..=180).contains(&val) {
                            self.handle_action(Action::SetFocusPreset(val));
                            return;
                        }
                    }
                    self.show_notice(if en {
                        "Enter 1 to 180 minutes."
                    } else {
                        "Masukkan durasi 1 sampai 180 menit."
                    });
                }
                Action::ToggleTimer => {
                    if self.vm.editing_custom_focus {
                        if let Ok(v) = self.vm.custom_focus_text.trim().parse::<i32>() {
                            if (1..=180).contains(&v) {
                                self.vm.config.focus_minutes = v;
                                self.vm.timer_seconds = v * 60;
                                self.vm.editing_custom_focus = false;
                                self.save_config();
                            }
                        }
                    }
                    self.vm.timer_running = !self.vm.timer_running;
                    if self.vm.timer_running && self.vm.timer_seconds <= 0 {
                        self.vm.timer_seconds = self.vm.config.focus_minutes * 60;
                    }
                }
                Action::ResetTimer => {
                    self.vm.timer_running = false;
                    self.vm.timer_is_break = false;
                    self.vm.timer_seconds = self.vm.config.focus_minutes * 60;
                }
                Action::StartDirectOffline => {
                    if self.vm.direct_starting {
                        return;
                    }
                    self.vm.direct_starting = true;
                    let app_clone = self.app.clone();
                    let tx = self.bg_tx.clone();
                    let hwnd_raw = self.hwnd as usize;
                    std::thread::spawn(move || {
                        let res = crate::shared::start_direct_offline(&app_clone);
                        let _ = tx.send(BgEvent::DirectApReady(res));
                        unsafe { PostMessageW(hwnd_raw as HWND, WM_BG_EVENT, 0, 0) };
                    });
                }
                Action::ToggleDirectQrStep => {
                    self.vm.direct_qr_step = if self.vm.direct_qr_step == 0 { 1 } else { 0 };
                    self.rebuild_qr();
                }
                Action::TogglePair => {
                    if self.vm.pairing_key.is_none() {
                        let (addrs, pref) = crate::shared::detect_lan_networks();
                        self.vm.addresses = addrs.into_iter().map(|a| a.to_string()).collect();
                        let cur_valid = self
                            .vm
                            .selected_ip
                            .as_ref()
                            .is_some_and(|ip| self.vm.addresses.contains(ip));
                        if !cur_valid {
                            self.vm.selected_ip = pref.map(|a| a.to_string());
                        }
                        if self.vm.addresses.is_empty() {
                            self.show_notice(if en {
                                "No Wi-Fi found. Click Direct Offline instead!"
                            } else {
                                "Tidak ada Wi-Fi. Pakai tombol Direct Offline!"
                            });
                            return;
                        }
                        crate::shared::activate_saved_pairing(&self.app);
                    } else {
                        {
                            let mut lib = self.app.library.lock().unwrap();
                            lib.pairing = None;
                        }
                        self.vm.direct_ap = None;
                        self.vm.direct_qr_step = 0;
                        let (addrs, pref) = crate::shared::detect_lan_networks();
                        self.vm.addresses = addrs.into_iter().map(|a| a.to_string()).collect();
                        self.vm.selected_ip = pref.map(|a| a.to_string());
                        crate::shared::stop_phone_server(&self.app);
                    }
                    self.sync_library_from_shared(false);
                }
                Action::CycleIp => {
                    if self.vm.addresses.len() >= 2 {
                        let cur = self.vm.selected_ip.as_deref().unwrap_or("");
                        let idx = self.vm.addresses.iter().position(|a| a == cur).unwrap_or(0);
                        self.vm.selected_ip = Some(self.vm.addresses[(idx + 1) % self.vm.addresses.len()].clone());
                        self.rebuild_qr();
                    }
                }
                Action::CopyPairLink => {
                    if let (Some(key), Some(ip)) = (&self.vm.pairing_key, &self.vm.selected_ip) {
                        let link = format!("http://{ip}:{}/{key}/", self.vm.phone_port);
                        clipboard_set_text(&link);
                        self.show_notice(if en { "Session link copied." } else { "Tautan sesi disalin." });
                    }
                }
                Action::SetTransferSub(s) => {
                    self.vm.transfer_sub = s;
                    self.vm.scroll_y = 0.0;
                }
                Action::PickFiles => {
                    self.dialog_open = true;
                    let picked = pick_open_files(
                        self.hwnd,
                        if en { "Select files for Luna Land" } else { "Pilih file untuk Luna Land" },
                        &[("All Files", "*.*")],
                        true,
                    );
                    self.dialog_open = false;
                    let auto_share = self.vm.pairing_key.is_some();
                    let mut ok_count = 0usize;
                    for path in picked {
                        if path.is_file() && add_local_file(&self.app, &path, auto_share).is_ok() {
                            ok_count += 1;
                        }
                    }
                    if ok_count > 0 {
                        self.sync_library_from_shared(false);
                        self.show_notice(if en {
                            format!("{ok_count} file(s) added.")
                        } else {
                            format!("{ok_count} file ditambahkan.")
                        });
                    }
                }
                Action::OpenFile(id, name) => {
                    match materialize_named_file(&self.app.directory, &id, &name) {
                        Ok(path) => {
                            let s = path.to_string_lossy().into_owned();
                            if !shell_open(&s) {
                                self.show_notice(if en { "Unable to open file." } else { "Gagal membuka file." });
                            }
                        }
                        Err(_) => {
                            self.show_notice(if en { "File not found." } else { "File tidak ditemukan." });
                        }
                    }
                    return;
                }
                Action::CopyFile(id, name) => {
                    match materialize_named_file(&self.app.directory, &id, &name) {
                        Ok(path) => {
                            if clipboard_set_files(&[path]) {
                                self.show_notice(if en {
                                    "File copied — press Ctrl+V to paste."
                                } else {
                                    "File disalin — tekan Ctrl+V untuk tempel."
                                });
                            } else {
                                self.show_notice(if en { "Clipboard unavailable." } else { "Clipboard tidak tersedia." });
                            }
                        }
                        Err(_) => {
                            self.show_notice(if en { "File not found." } else { "File tidak ditemukan." });
                        }
                    }
                    return;
                }
                Action::ShareFile(id) => {
                    {
                        let mut lib = self.app.library.lock().unwrap();
                        if let Some(key) = lib.pairing.clone() {
                            if let Some(f) = lib.files.iter_mut().find(|f| f.id.to_string() == id) {
                                f.shared_with = Some(key);
                                let _ = persist_library(&self.app.directory, &lib.files);
                            }
                        }
                    }
                    self.sync_library_from_shared(false);
                }
                Action::SaveFile(id, name) => {
                    self.dialog_open = true;
                    let dest = pick_save_file(
                        self.hwnd,
                        if en { "Save file from Luna Land" } else { "Simpan file dari Luna Land" },
                        &name,
                        &[("All Files", "*.*")],
                    );
                    self.dialog_open = false;
                    if let Some(target) = dest {
                        let src = self.app.directory.join("files").join(&id);
                        match std::fs::copy(src, target) {
                            Ok(_) => self.show_notice(if en { "File saved." } else { "File tersimpan." }),
                            Err(_) => self.show_notice(if en { "Failed to save file." } else { "Gagal menyimpan file." }),
                        }
                    }
                }
                Action::DeleteFile(id, _) => {
                    {
                        let mut lib = self.app.library.lock().unwrap();
                        lib.files.retain(|f| f.id.to_string() != id);
                        let _ = persist_library(&self.app.directory, &lib.files);
                        remove_stored_file(&self.app.directory, &id);
                    }
                    self.sync_library_from_shared(false);
                }
                Action::FocusNoteField => {
                    self.vm.focused_field = Some(TextFieldId::TransferNote);
                    self.set_keyboard_active(true);
                }
                Action::SendNote => {
                    let msg = self.vm.note_draft.trim().to_string();
                    if msg.is_empty() {
                        return;
                    }
                    {
                        let mut lib = self.app.library.lock().unwrap();
                        if lib.notes.len() >= 30 {
                            lib.notes.remove(0);
                        }
                        lib.notes.push(Note::new(false, msg));
                        let _ = persist_notes(&self.app.directory, &lib.notes);
                    }
                    self.vm.note_draft.clear();
                    self.sync_library_from_shared(false);
                }
                Action::DeleteNote(id) => {
                    if let Ok(uuid) = uuid::Uuid::parse_str(&id) {
                        if crate::shared::delete_note_by_id(&self.app, uuid) {
                            self.sync_library_from_shared(false);
                            self.show_notice(if en { "Message deleted." } else { "Pesan dihapus." });
                        }
                    }
                }
                Action::CopyText(txt) => {
                    clipboard_set_text(&txt);
                    self.show_notice(if en { "Copied to clipboard." } else { "Disalin ke clipboard." });
                }
                Action::MediaPrev => {
                    send_vk(0xB1);
                    self.spawn_media_poll();
                }
                Action::MediaPlayPause => {
                    send_vk(0xB3);
                    self.spawn_media_poll();
                }
                Action::MediaNext => {
                    send_vk(0xB0);
                    self.spawn_media_poll();
                }
                Action::SeekBar => {}
                Action::ImportLrc => {
                    self.dialog_open = true;
                    let picked = pick_open_files(
                        self.hwnd,
                        if en { "Select Synced Lyrics (.LRC)" } else { "Pilih File Lirik (.LRC)" },
                        &[("Lyrics (*.lrc;*.txt)", "*.lrc;*.txt")],
                        false,
                    );
                    self.dialog_open = false;
                    if let Some(path) = picked.first() {
                        if let Ok(raw) = std::fs::read_to_string(path) {
                            self.vm.lyrics = parse_lrc(&raw);
                            self.vm.lyric_candidates.clear();
                            self.vm.lyric_candidate_idx = 0;
                            self.vm.lyric_translations.clear();
                            self.vm.lyric_translating = false;
                            self.vm.lyric_active_idx = self.vm.current_lyric_info().map(|(i, _, _)| i);
                            self.vm.lyric_prev_idx = None;
                            self.vm.lyric_prev_text.clear();
                            self.vm.lyric_scroll = 0.0;
                            self.vm.lyric_offset = 0.0;
                            self.sync_lyric_pill_width();
                            if self.vm.lyrics.is_empty() {
                                self.show_notice(if en {
                                    "No timed lyrics found in file."
                                } else {
                                    "File tidak memuat lirik dengan penanda waktu."
                                });
                            } else if self.vm.config.lyrics_translate {
                                self.spawn_lyric_translation();
                            }
                        }
                    }
                }
                Action::OffsetLrc(tenths) => {
                    if tenths == 0 {
                        self.vm.lyric_offset = 0.0;
                    } else {
                        self.vm.lyric_offset = (self.vm.lyric_offset + tenths as f64 / 10.0).clamp(-30.0, 30.0);
                    }
                    if !self.vm.media.title.trim().is_empty() {
                        self.lyric_sync_store.set(
                            &self.vm.media.title,
                            &self.vm.media.artist,
                            self.vm.lyric_offset,
                            self.vm.lyric_candidate_idx,
                        );
                        let _ = self.lyric_sync_store.save(&self.app.directory);
                    }
                    self.vm.lyric_active_idx = self.vm.current_lyric_info().map(|(i, _, _)| i);
                    self.vm.lyric_scroll = 0.0;
                    self.sync_lyric_pill_width();
                }
                Action::CycleLyricCandidate => {
                    if self.vm.lyric_candidates.len() > 1 {
                        let next_idx = (self.vm.lyric_candidate_idx + 1) % self.vm.lyric_candidates.len();
                        self.vm.lyric_offset = 0.0;
                        self.apply_lyric_candidate(next_idx, true);
                        let label = format!(
                            "{} {}/{}",
                            if en { "Lyrics version" } else { "Versi lirik" },
                            next_idx + 1,
                            self.vm.lyric_candidates.len()
                        );
                        self.show_notice(label);
                    }
                }
                Action::ToggleLyricsTranslate => {
                    self.vm.config.lyrics_translate = !self.vm.config.lyrics_translate;
                    self.save_config();
                    if self.vm.config.lyrics_translate {
                        self.spawn_lyric_translation();
                    } else {
                        self.vm.lyric_translations.clear();
                        self.vm.lyric_translating = false;
                        self.sync_lyric_pill_width();
                    }
                    self.renderer.invalidate_compact();
                    self.renderer.invalidate_expanded();
                    self.ensure_anim_timer(true);
                }
                Action::VolDown => {
                    if self.vm.config.hud_osd {
                        if let Some((vol, muted)) = win_audio::step_master_volume(-0.04) {
                            let pct = (vol * 100.0).round() as u8;
                            self.last_volume = Some((pct, muted));
                            self.show_hud(HudKind::Volume { pct, muted }, 1800);
                            return;
                        }
                    }
                    send_vk(0xAE);
                }
                Action::VolMute => {
                    if self.vm.config.hud_osd {
                        if let Some((vol, muted)) = win_audio::toggle_master_mute() {
                            let pct = (vol * 100.0).round() as u8;
                            self.last_volume = Some((pct, muted));
                            self.show_hud(HudKind::Volume { pct, muted }, 1800);
                            return;
                        }
                    }
                    send_vk(0xAD);
                }
                Action::VolUp => {
                    if self.vm.config.hud_osd {
                        if let Some((vol, muted)) = win_audio::step_master_volume(0.04) {
                            let pct = (vol * 100.0).round() as u8;
                            self.last_volume = Some((pct, muted));
                            self.show_hud(HudKind::Volume { pct, muted }, 1800);
                            return;
                        }
                    }
                    send_vk(0xAF);
                }
                Action::CaptureFullScreen => {
                    self.set_expanded(false);
                    unsafe { ShowWindow(self.hwnd, SW_HIDE) };
                    std::thread::sleep(Duration::from_millis(160));
                    let result = capture_fullscreen_png();
                    unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
                    match result {
                        Ok((_, copied)) => {
                            let msg = match (copied, en) {
                                (true, true) => "Saved PNG to Pictures\\Lunare & copied.",
                                (false, true) => "Saved PNG to Pictures\\Lunare.",
                                (true, false) => "PNG tersimpan di Pictures\\Lunare & disalin.",
                                (false, false) => "PNG tersimpan di Pictures\\Lunare.",
                            };
                            self.vm.capture_status = msg.into();
                            self.show_toast("L", if en { "Screenshot Saved" } else { "Gambar Tersimpan" }, msg);
                        }
                        Err(_) => {
                            self.show_notice(if en { "Screen capture failed." } else { "Gagal tangkap layar." });
                        }
                    }
                }
                Action::SnipArea => {
                    self.set_expanded(false);
                    unsafe { ShowWindow(self.hwnd, SW_HIDE) };
                    std::thread::sleep(Duration::from_millis(180));
                    send_snip_hotkey(0x53);
                    std::thread::sleep(Duration::from_millis(700));
                    unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
                }
                Action::RecordArea => {
                    self.set_expanded(false);
                    unsafe { ShowWindow(self.hwnd, SW_HIDE) };
                    std::thread::sleep(Duration::from_millis(180));
                    send_snip_hotkey(0x52);
                    std::thread::sleep(Duration::from_millis(700));
                    unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
                }
                Action::OpenPicturesFolder => {
                    if let Some(p) = std::env::var_os("USERPROFILE") {
                        let dir = PathBuf::from(p).join("Pictures").join("Lunare");
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = shell_open(&dir.to_string_lossy());
                    }
                }
                Action::SetControlSub(s) => {
                    self.vm.control_sub = s;
                    self.vm.scroll_y = 0.0;
                    if s == 0 {
                        self.vm.sys = sample_system_stats(&mut self.cpu_sampler);
                    } else if s == 1 {
                        self.vm.audio_outputs = win_audio::list_audio_outputs();
                    } else if s == 2 {
                        self.vm.voice_ai_ready = is_local_ai_ready(&self.app.directory);
                    } else if s == 4 {
                        let _ = self.refresh_downloads(false);
                    }
                }
                Action::SelectAudioOutput(id) => {
                    if win_audio::set_default_audio_output(&id) {
                        self.last_audio_device_id = Some(id.clone());
                        self.vm.audio_outputs = win_audio::list_audio_outputs();
                        if let Some(dev) = self.vm.audio_outputs.iter().find(|d| d.id == id) {
                            let msg = if en {
                                format!("Output: {}", dev.name)
                            } else {
                                format!("Audio: {}", dev.name)
                            };
                            self.show_notice(msg);
                        }
                    } else {
                        self.show_notice(if en {
                            "Failed switching audio output."
                        } else {
                            "Gagal mengganti output audio."
                        });
                    }
                }
                Action::RefreshAudioOutputs => {
                    self.vm.audio_outputs = win_audio::list_audio_outputs();
                }
                Action::ToggleVoiceType => {
                    self.toggle_voice_type();
                    return;
                }
                Action::InstallVoiceAi => {
                    self.start_voice_ai_install();
                    return;
                }
                Action::CycleVoiceLang => {
                    self.vm.voice_lang = match self.vm.voice_lang {
                        "auto" => "id",
                        "id" => "en",
                        _ => "auto",
                    };
                }
                Action::ClearVoiceHistory => {
                    self.vm.voice_history.clear();
                    self.vm.voice_last_text = None;
                }
                Action::RunPingTest => {
                    self.vm.ping_status = PingStatus::Testing;
                    let host_s = self.vm.ping_host.to_string();
                    let tx = self.bg_tx.clone();
                    let hwnd_raw = self.hwnd as usize;
                    std::thread::spawn(move || {
                        let res = ping_host(&host_s);
                        let _ = tx.send(BgEvent::PingDone(res));
                        unsafe { PostMessageW(hwnd_raw as HWND, WM_BG_EVENT, 0, 0) };
                    });
                }
                Action::CyclePingHost => {
                    self.vm.ping_host = match self.vm.ping_host {
                        "1.1.1.1" => "8.8.8.8",
                        "8.8.8.8" => "google.com",
                        _ => "1.1.1.1",
                    };
                    self.vm.ping_status = PingStatus::Idle;
                }
                Action::PowerAction(kind) => match kind {
                    "lock" => {
                        self.vm.pending_power_confirm = None;
                        self.set_expanded(false);
                        lock_workstation();
                    }
                    "sleep" => {
                        self.vm.pending_power_confirm = None;
                        self.set_expanded(false);
                        sleep_system();
                    }
                    "restart" | "shutdown" => {
                        if self.vm.pending_power_confirm == Some(kind) {
                            self.vm.pending_power_confirm = None;
                            self.power_confirm_until = None;
                            if kind == "restart" {
                                restart_system();
                            } else {
                                shutdown_system();
                            }
                        } else {
                            self.vm.pending_power_confirm = Some(kind);
                            self.power_confirm_until = Some(Instant::now() + Duration::from_secs(4));
                        }
                    }
                    _ => {}
                },
                Action::OpenDownloadsFolder => {
                    if let Some(p) = std::env::var_os("USERPROFILE") {
                        let d = PathBuf::from(p).join("Downloads");
                        let _ = shell_open(&d.to_string_lossy());
                    }
                }
                Action::CopyMcpConfig => {
                    clipboard_set_text(&mcp_config_snippet());
                    self.show_notice(if en {
                        "AI Agent MCP config copied."
                    } else {
                        "Config MCP AI Agent disalin."
                    });
                }
                Action::ToggleMicMute => {
                    let target = !self.vm.mic_muted.unwrap_or(false);
                    match win_audio::set_mic_mute(target) {
                        Ok(true) => {
                            self.vm.mic_muted = Some(target);
                            let msg = match (target, en) {
                                (true, true) => "Microphone muted.",
                                (false, true) => "Microphone active.",
                                (true, false) => "Mikrofon dibisukan.",
                                (false, false) => "Mikrofon diaktifkan.",
                            };
                            self.show_notice(msg);
                        }
                        _ => self.show_notice(if en {
                            "No active microphone found."
                        } else {
                            "Mikrofon aktif tidak ditemukan."
                        }),
                    }
                }
                Action::WinShortcut(kind) => {
                    let target = match kind {
                        "wifi" => "ms-settings:network-wifi",
                        "bluetooth" => "ms-settings:bluetooth",
                        "display" => "ms-settings:display",
                        "sound" => "ms-settings:sound",
                        "camera" => "ms-settings:privacy-webcam",
                        "privacy" => "ms-settings:privacy-microphone",
                        "notifications" => "ms-settings:notifications",
                        "notif_access" => "ms-settings:privacy-notifications",
                        "taskmgr" => "taskmgr.exe",
                        "control" => "control.exe",
                        "search" => {
                            self.set_expanded(false);
                            let _ = shell_open("shell:::{2559a1f8-21d7-11d4-bdaf-00c04f60b9f0}");
                            return;
                        }
                        "explorer" => "explorer.exe",
                        "calculator" => "calc.exe",
                        "notepad" => "notepad.exe",
                        "calendar" => "ms-settings:dateandtime",
                        "downloads" => {
                            if let Some(p) = std::env::var_os("USERPROFILE") {
                                let d = PathBuf::from(p).join("Downloads");
                                let _ = shell_open(&d.to_string_lossy());
                            }
                            return;
                        }
                        _ => return,
                    };
                    let _ = shell_open(target);
                }
                Action::ClipCapture => {
                    if let Some(txt) = clipboard_get_text() {
                        if !txt.trim().is_empty() {
                            let capped: String = txt.chars().take(4000).collect();
                            self.vm.clips.retain(|c| c != &capped);
                            self.vm.clips.insert(0, capped);
                            self.vm.clips.truncate(200);
                            if let Ok(s) = serde_json::to_string(&self.vm.clips) {
                                let tmp = self.app.directory.join(format!("clips.{}.next", uuid::Uuid::new_v4().simple()));
                                if std::fs::write(&tmp, s).is_ok() {
                                    let _ = std::fs::rename(&tmp, self.app.directory.join("clips.json"));
                                }
                            }
                        } else {
                            self.show_notice(if en { "Clipboard is empty." } else { "Clipboard kosong." });
                        }
                    } else {
                        self.show_notice(if en { "No text in clipboard." } else { "Belum ada teks di clipboard." });
                    }
                }
                Action::ClipOtp => {
                    if let Some(txt) = clipboard_get_text() {
                        if let Some(code) = extract_otp(&txt) {
                            clipboard_set_text(&code);
                            self.show_notice(if en {
                                format!("OTP copied: {code}")
                            } else {
                                format!("Kode OTP disalin: {code}")
                            });
                            return;
                        }
                    }
                    self.show_notice(if en {
                        "No 4–8 digit code found."
                    } else {
                        "Tidak ada kode 4–8 digit."
                    });
                }
                Action::ClipClear => {
                    self.vm.clips.clear();
                    self.vm.scroll_y = 0.0;
                    let _ = std::fs::remove_file(self.app.directory.join("clips.json"));
                }
                Action::SetConvertQuality(q) => {
                    self.vm.convert_quality = q.clamp(15, 95);
                    self.renderer.invalidate_expanded();
                }
                Action::OpenConvertFolder => {
                    if let Some(ref dir) = self.vm.convert_out_dir {
                        let _ = shell_open(&dir.to_string_lossy());
                    }
                }
                Action::RunFileConvert(mode) => {
                    if self.vm.convert_busy || self.dialog_open {
                        return;
                    }
                    let (title, filters, multi): (&str, &[(&str, &str)], bool) = match mode {
                        "pdf2jpg" => (
                            if en { "Select PDF to Convert to JPG" } else { "Pilih PDF untuk Diubah ke JPG" },
                            &[("PDF (*.pdf)", "*.pdf")],
                            false,
                        ),
                        "merge_pdf" => (
                            if en { "Select 2 or More PDFs to Merge" } else { "Pilih 2 atau Lebih PDF untuk Digabung" },
                            &[("PDF (*.pdf)", "*.pdf")],
                            true,
                        ),
                        "pdf2word" => (
                            if en { "Select PDF to Convert to Word (.docx)" } else { "Pilih PDF untuk Diubah ke Word (.docx)" },
                            &[("PDF (*.pdf)", "*.pdf")],
                            false,
                        ),
                        "office2pdf" => (
                            if en { "Select Word or PowerPoint to Convert to PDF" } else { "Pilih Word atau PowerPoint ke PDF" },
                            &[("Word / PowerPoint (*.docx;*.doc;*.rtf;*.pptx;*.ppt)", "*.docx;*.doc;*.rtf;*.pptx;*.ppt")],
                            false,
                        ),
                        "img2pdf" => (
                            if en { "Select Image(s) to Convert to PDF" } else { "Pilih Satu atau Banyak Gambar ke PDF" },
                            &[("Images (*.jpg;*.jpeg;*.png;*.webp)", "*.jpg;*.jpeg;*.png;*.webp")],
                            true,
                        ),
                        _ => (
                            if en { "Select Image (JPG / PNG / WebP)" } else { "Pilih Gambar (JPG / PNG / WebP)" },
                            &[("Images (*.jpg;*.jpeg;*.png;*.webp)", "*.jpg;*.jpeg;*.png;*.webp")],
                            false,
                        ),
                    };
                    self.dialog_open = true;
                    let picked = pick_open_files(self.hwnd, title, filters, multi);
                    self.dialog_open = false;
                    if picked.is_empty() {
                        return;
                    }
                    let q = self.vm.convert_quality;
                    let mode_s = mode.to_string();
                    let data_dir = self.app.directory.clone();
                    self.vm.convert_busy = true;
                    self.vm.convert_status = if mode == "pdf2word"
                        && !data_dir.join("tools").join("pdf2docx").join(".ready").is_file()
                    {
                        if en {
                            "Setting up PDF → Word engine (one-time)..."
                        } else {
                            "Menyiapkan engine PDF → Word (sekali saja)..."
                        }
                        .to_string()
                    } else {
                        String::new()
                    };
                    self.vm.convert_out_dir = None;
                    self.renderer.invalidate_expanded();
                    let tx = self.bg_tx.clone();
                    let hwnd_raw = self.hwnd as isize;
                    std::thread::spawn(move || {
                        let res = match mode_s.as_str() {
                            "jpg" => crate::file_tools::compress_to_jpeg(&picked[0], q),
                            "png" => crate::file_tools::convert_to_png(&picked[0]),
                            "webp" => crate::file_tools::convert_to_webp(&picked[0]),
                            "img2pdf" => crate::file_tools::images_to_pdf(&picked, q),
                            "pdf2jpg" => crate::file_tools::pdf_to_jpg(&picked[0], q),
                            "merge_pdf" => crate::file_tools::merge_pdfs(&picked),
                            "pdf2word" => crate::file_tools::pdf_to_word(&picked[0], &data_dir, en),
                            "office2pdf" => crate::file_tools::office_to_pdf(&picked[0], en),
                            _ => Err("Unknown convert mode".into()),
                        };
                        let _ = tx.send(BgEvent::ConvertDone(res));
                        unsafe { PostMessageW(hwnd_raw as HWND, WM_BG_EVENT, 0, 0) };
                    });
                }
                Action::SetAiProvider(prov) => {
                    self.vm.config.ai_provider = crate::ai_client::normalize_provider(prov).into();
                    self.vm.ai_error.clear();
                    self.save_config();
                    self.renderer.invalidate_expanded();
                    self.paint();
                }
                Action::CycleAiProvider => {
                    let next = crate::ai_client::next_provider(&self.vm.config.ai_provider);
                    self.vm.config.ai_provider = next.into();
                    self.vm.ai_error.clear();
                    self.save_config();
                    self.renderer.invalidate_expanded();
                    self.paint();
                }
                Action::PasteAiKey => {
                    if let Some(raw) = clipboard_get_text() {
                        let key = raw.trim().to_string();
                        if key.len() < 12 || key.len() > 512 || !key.bytes().all(|b| (0x21..=0x7E).contains(&b)) {
                            self.show_notice(if en {
                                "Clipboard does not look like a valid API key."
                            } else {
                                "Isi clipboard bukan API key yang valid."
                            });
                        } else {
                            self.vm.config.ai_api_key = key;
                            self.vm.ai_error.clear();
                            self.save_config();
                            self.show_notice(if en {
                                "API key saved locally."
                            } else {
                                "API key tersimpan lokal."
                            });
                            self.renderer.invalidate_expanded();
                            self.paint();
                        }
                    } else {
                        self.show_notice(if en {
                            "Copy your API key to clipboard first."
                        } else {
                            "Copy API key kamu ke clipboard dulu."
                        });
                    }
                }
                Action::ClearAiKey => {
                    self.ai_req_seq = self.ai_req_seq.wrapping_add(1);
                    self.vm.ai_busy = false;
                    self.vm.config.ai_api_key.clear();
                    self.vm.ai_messages.clear();
                    self.vm.ai_error.clear();
                    self.vm.ai_prompt.clear();
                    self.vm.ai_scroll = 0.0;
                    self.save_config();
                    self.renderer.invalidate_expanded();
                    self.paint();
                }
                Action::OpenAiKeyUrl => {
                    let url = crate::ai_client::provider_key_url(&self.vm.config.ai_provider);
                    let _ = shell_open(url);
                }
                Action::FocusAiPrompt => {
                    self.vm.focused_field = Some(TextFieldId::AiPrompt);
                    self.set_keyboard_active(true);
                }
                Action::SendAiPrompt => {
                    let prompt = self.vm.ai_prompt.trim().to_string();
                    if prompt.is_empty() || self.vm.ai_busy {
                        return;
                    }
                    self.vm.ai_prompt.clear();
                    self.spawn_ai_request(prompt.clone(), prompt);
                }
                Action::AiClipboardAction(kind) => {
                    if self.vm.ai_busy {
                        return;
                    }
                    let Some(clip) = clipboard_get_text().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
                        self.show_notice(if en {
                            "Clipboard is empty. Copy text first."
                        } else {
                            "Clipboard kosong. Copy teks dulu."
                        });
                        return;
                    };
                    let clip_trim: String = clip.chars().take(6000).collect();
                    let label = match (kind, en) {
                        ("summarize", true) => "Summarize clipboard",
                        ("summarize", false) => "Ringkas clipboard",
                        ("translate", true) => "Translate clipboard",
                        ("translate", false) => "Terjemahin clipboard",
                        ("explain", true) => "Explain clipboard",
                        _ => "Jelasin clipboard",
                    };
                    let prompt = match (kind, en) {
                        ("summarize", true) => format!("Summarize this clearly in 3-5 short bullet points:\n\n{clip_trim}"),
                        ("summarize", false) => format!("Ringkas teks berikut secara padat dalam 3-5 poin singkat:\n\n{clip_trim}"),
                        ("translate", true) => format!("Translate this cleanly (to English if foreign, or to Indonesian if English). Output only the translation:\n\n{clip_trim}"),
                        ("translate", false) => format!("Terjemahkan teks ini secara natural (ke bahasa Indonesia jika asing, atau ke bahasa Inggris jika Indonesia). Tulis terjemahannya saja:\n\n{clip_trim}"),
                        ("explain", true) => format!("Explain this simply and clearly:\n\n{clip_trim}"),
                        _ => format!("Jelaskan ini dengan bahasa sederhana dan jelas:\n\n{clip_trim}"),
                    };
                    self.spawn_ai_request(label.to_string(), prompt);
                }
                Action::CopyAiAnswer => {
                    if let Some((_, ans)) = self.vm.ai_messages.iter().rev().find(|(is_u, _)| !*is_u) {
                        clipboard_set_text(ans);
                        self.show_notice(if en { "Answer copied." } else { "Jawaban disalin." });
                    }
                }
                Action::ClearAiChat => {
                    self.ai_req_seq = self.ai_req_seq.wrapping_add(1);
                    self.vm.ai_busy = false;
                    self.vm.ai_messages.clear();
                    self.vm.ai_error.clear();
                    self.vm.ai_prompt.clear();
                    self.vm.ai_scroll = 0.0;
                    self.renderer.invalidate_expanded();
                    self.paint();
                }
                Action::ToggleShape => {
                    self.vm.config.notch_mode = !self.vm.config.notch_mode;
                    self.save_config();
                    self.renderer.invalidate_compact();
                    self.renderer.invalidate_expanded();
                    self.last_anim = Instant::now();
                    self.ensure_anim_timer(true);
                    self.paint();
                }
                Action::CycleGlassTheme => {
                    let next = crate::state::next_glass_theme(&self.vm.config.glass_theme);
                    self.vm.config.glass_theme = next.into();
                    self.save_config();
                    self.renderer.invalidate_compact();
                    self.renderer.invalidate_expanded();
                    if self.vm.config.glass_theme != "obsidian" {
                        self.last_anim = Instant::now();
                        self.ensure_anim_timer(true);
                    }
                    self.paint();
                }
                Action::CycleMonitorMode => {
                    let count = enumerate_monitors().len().max(1);
                    let mut opts: Vec<String> = vec!["primary".into()];
                    for idx in 1..=count {
                        opts.push(idx.to_string());
                    }
                    opts.push("cursor".into());
                    let cur_pos = opts
                        .iter()
                        .position(|m| m == &self.vm.config.monitor_mode)
                        .unwrap_or(0);
                    self.vm.config.monitor_mode = opts[(cur_pos + 1) % opts.len()].clone();
                    self.save_config();
                    self.refresh_target_monitor(true);
                }
                Action::ToggleAutoPeek => {
                    self.vm.config.auto_peek = !self.vm.config.auto_peek;
                    self.save_config();
                    self.update_peek_state();
                    self.ensure_anim_timer(true);
                }
                Action::ToggleAutoStart => {
                    let next = !self.vm.config.auto_start;
                    if set_autostart_enabled(next) {
                        self.vm.config.auto_start = next;
                        self.save_config();
                    }
                }
                Action::ToggleHudOsd => {
                    self.vm.config.hud_osd = !self.vm.config.hud_osd;
                    HOOK_HUD_ENABLED.store(self.vm.config.hud_osd, Ordering::Relaxed);
                    self.save_config();
                }
                Action::ToggleSysPill => {
                    self.vm.config.show_sys_pill = !self.vm.config.show_sys_pill;
                    if self.vm.config.show_sys_pill {
                        self.vm.sys = sample_system_stats(&mut self.cpu_sampler);
                    }
                    self.save_config();
                    self.renderer.invalidate_compact();
                    self.ensure_anim_timer(true);
                }
                Action::ToggleLanguage => {
                    self.vm.config.language = if en { "id".into() } else { "en".into() };
                    self.refresh_clock_label();
                    if self.vm.config.lyrics_translate && !self.vm.lyrics.is_empty() {
                        self.spawn_lyric_translation();
                    }
                    self.save_config();
                }
                Action::ToggleAutoLyrics => {
                    self.vm.config.auto_lyrics = !self.vm.config.auto_lyrics;
                    if !self.vm.config.auto_lyrics {
                        self.vm.lyrics.clear();
                        self.vm.lyric_candidates.clear();
                        self.vm.lyric_translations.clear();
                        self.vm.lyrics_loading = false;
                    } else {
                        self.last_lyric_track.clear();
                        self.spawn_media_poll();
                    }
                    self.save_config();
                }
                Action::ToggleLyricKaraoke => {
                    self.vm.config.lyric_karaoke = !self.vm.config.lyric_karaoke;
                    self.save_config();
                    self.renderer.invalidate_compact();
                    self.renderer.invalidate_expanded();
                }
                Action::ToggleClockIdle => {
                    self.vm.config.show_clock_idle = !self.vm.config.show_clock_idle;
                    if self.vm.config.show_clock_idle {
                        self.mini_override = None;
                        self.vm.peek_retracted = false;
                    }
                    self.refresh_clock_label();
                    self.save_config();
                    self.renderer.invalidate_compact();
                    self.ensure_anim_timer(true);
                }
                Action::ToggleClockDate => {
                    self.vm.config.clock_show_date = !self.vm.config.clock_show_date;
                    if self.vm.config.clock_show_date && !self.vm.config.show_clock_idle {
                        self.vm.config.show_clock_idle = true;
                        self.mini_override = None;
                        self.vm.peek_retracted = false;
                    }
                    self.refresh_clock_label();
                    self.save_config();
                    self.renderer.invalidate_compact();
                    self.ensure_anim_timer(true);
                }
                Action::ToggleMirrorPcNotifs => {
                    self.vm.config.mirror_pc_notifications = !self.vm.config.mirror_pc_notifications;
                    self.save_config();
                }
                Action::ToggleDownloadsPill => {
                    self.vm.config.show_downloads_pill = !self.vm.config.show_downloads_pill;
                    self.save_config();
                    self.renderer.invalidate_compact();
                    self.ensure_anim_timer(true);
                }
                Action::ToggleFullscreenHide => {
                    self.vm.config.fullscreen_auto_hide = !self.vm.config.fullscreen_auto_hide;
                    self.save_config();
                }
                Action::ToggleSilent => {
                    self.vm.config.silent = !self.vm.config.silent;
                    self.save_config();
                }
                Action::ToggleAutoBreak => {
                    self.vm.config.auto_break = !self.vm.config.auto_break;
                    self.save_config();
                }
                Action::CheckUpdate => {
                    if matches!(
                        self.vm.update_status,
                        UpdateStatus::Checking | UpdateStatus::Downloading(_)
                    ) {
                        return;
                    }
                    self.vm.update_status = UpdateStatus::Checking;
                    let repo = self.vm.config.update_repo.clone();
                    let tx = self.bg_tx.clone();
                    let hwnd_raw = self.hwnd as usize;
                    std::thread::spawn(move || {
                        let res = check_latest_release(&repo);
                        let _ = tx.send(BgEvent::UpdateChecked(res));
                        unsafe { PostMessageW(hwnd_raw as HWND, WM_BG_EVENT, 0, 0) };
                    });
                }
                Action::InstallUpdate => {
                    if matches!(self.vm.update_status, UpdateStatus::Downloading(_)) {
                        return;
                    }
                    let Some(info) = self.latest_release.clone() else {
                        return;
                    };
                    let Some(url) = info.asset_url else {
                        let _ = shell_open(&info.release_url);
                        return;
                    };
                    let name = info.asset_name.unwrap_or_else(|| "Luna-Land.exe".into());
                    self.vm.update_status = UpdateStatus::Downloading(0);
                    if self.vm.expanded && self.vm.active_tab == Tab::Notifications {
                        self.vm.active_tab = Tab::Settings;
                        self.vm.scroll_y = 0.0;
                        self.renderer.invalidate_expanded();
                        self.show_notice(if en {
                            "Downloading update…"
                        } else {
                            "Mengunduh pembaruan…"
                        });
                    }
                    if let Some(ref mut banner) = self.vm.update_banner {
                        banner.downloading = Some(0);
                        self.renderer.invalidate_overlay();
                    }
                    let tx = self.bg_tx.clone();
                    let hwnd_raw = self.hwnd as usize;
                    let dir = self.app.directory.clone();
                    std::thread::spawn(move || {
                        let tx_p = tx.clone();
                        let res = download_and_install_update(&url, &name, &dir, move |pct| {
                            let _ = tx_p.send(BgEvent::UpdateProgress(pct));
                            unsafe { PostMessageW(hwnd_raw as HWND, WM_BG_EVENT, 0, 0) };
                        });
                        let _ = tx.send(BgEvent::UpdateFinished(res));
                        unsafe { PostMessageW(hwnd_raw as HWND, WM_BG_EVENT, 0, 0) };
                    });
                }
                Action::OpenReleasePage => {
                    if let Some(info) = &self.latest_release {
                        let _ = shell_open(&info.release_url);
                    }
                    self.vm.update_banner = None;
                    self.ensure_anim_timer(true);
                }
                Action::OpenGithub => {
                    let _ = shell_open("https://github.com/fibzzyy/luna-land");
                    return;
                }
                Action::OpenGithubIssues => {
                    let _ = shell_open("https://github.com/fibzzyy/luna-land/issues");
                    return;
                }
                Action::OpenSupport => {
                    let _ = shell_open("https://sociabuzz.com/aezrayt/tribe");
                    return;
                }
                Action::StartTour => {
                    if self.vm.expanded {
                        self.vm.expanded = false;
                        self.vm.pinned = false;
                        self.vm.focused_field = None;
                        self.set_keyboard_active(false);
                    }
                    self.vm.toast = None;
                    self.toast_until = None;
                    self.vm.peek_retracted = false;
                    self.vm.tour_step = Some(0);
                    self.renderer.invalidate_overlay();
                    self.last_anim = Instant::now();
                    self.ensure_anim_timer(true);
                }
                Action::TourNext => {
                    if let Some(step) = self.vm.tour_step {
                        if step < 4 {
                            self.vm.tour_step = Some(step + 1);
                            self.renderer.invalidate_overlay();
                            self.last_anim = Instant::now();
                            self.ensure_anim_timer(true);
                        } else {
                            self.vm.tour_step = None;
                            self.vm.config.onboarded = true;
                            self.vm.config.last_seen_version = APP_VERSION.into();
                            self.save_config();
                            self.maybe_reveal_pending_update();
                            self.last_anim = Instant::now();
                            self.ensure_anim_timer(true);
                        }
                    }
                }
                Action::TourPrev => {
                    if let Some(step) = self.vm.tour_step {
                        if step > 1 {
                            self.vm.tour_step = Some(step - 1);
                            self.renderer.invalidate_overlay();
                            self.last_anim = Instant::now();
                            self.ensure_anim_timer(true);
                        }
                    }
                }
                Action::TourSkip | Action::TourFinish => {
                    self.vm.tour_step = None;
                    self.vm.config.onboarded = true;
                    self.vm.config.last_seen_version = APP_VERSION.into();
                    self.save_config();
                    self.maybe_reveal_pending_update();
                    self.last_anim = Instant::now();
                    self.ensure_anim_timer(true);
                }
                Action::DismissUpdateBanner => {
                    if let Some(banner) = self.vm.update_banner.take() {
                        self.vm.config.dismissed_update_version = banner.version;
                        self.save_config();
                    }
                    self.last_anim = Instant::now();
                    self.ensure_anim_timer(true);
                }
                Action::SnoozeUpdateBanner => {
                    if self.vm.update_banner.take().is_some() {
                        self.vm.config.snoozed_update_until = now_unix_epoch().saturating_add(86_400);
                        self.save_config();
                    }
                    self.last_anim = Instant::now();
                    self.ensure_anim_timer(true);
                }
                Action::ImportJson => {
                    self.dialog_open = true;
                    let picked = pick_open_files(
                        self.hwnd,
                        if en { "Import Luna Land Backup" } else { "Impor Cadangan Luna Land" },
                        &[("Luna Land JSON (*.json)", "*.json")],
                        false,
                    );
                    self.dialog_open = false;
                    if let Some(path) = picked.first() {
                        if let Ok(raw) = std::fs::read_to_string(path) {
                            if let Ok(mut cfg) = serde_json::from_str::<UiConfig>(&raw) {
                                cfg.normalize();
                                if cfg.ai_api_key.trim().is_empty() {
                                    cfg.ai_api_key = self.vm.config.ai_api_key.clone();
                                }
                                if cfg.saved_pairing_key.trim().is_empty() {
                                    cfg.saved_pairing_key = self.vm.config.saved_pairing_key.clone();
                                }
                                if cfg.saved_direct_ssid.trim().is_empty() {
                                    cfg.saved_direct_ssid = self.vm.config.saved_direct_ssid.clone();
                                }
                                if cfg.saved_direct_pass.trim().is_empty() {
                                    cfg.saved_direct_pass = self.vm.config.saved_direct_pass.clone();
                                }
                                self.vm.config = cfg;
                                HOOK_HUD_ENABLED.store(self.vm.config.hud_osd, Ordering::Relaxed);
                                sync_autostart_entry(self.vm.config.auto_start);
                                self.vm.timer_seconds = self.vm.config.focus_minutes * 60;
                                self.save_config();
                                self.refresh_clock_label();
                                self.refresh_target_monitor(true);
                                self.update_peek_state();
                                self.renderer.invalidate_all();
                                self.show_notice(if en { "Backup restored." } else { "Cadangan diterapkan." });
                                return;
                            }
                        }
                        self.show_notice(if en { "Invalid JSON backup." } else { "File JSON tidak valid." });
                    }
                }
                Action::ExportJson => {
                    self.dialog_open = true;
                    let dest = pick_save_file(
                        self.hwnd,
                        if en { "Export Luna Land Backup" } else { "Ekspor Cadangan Luna Land" },
                        "LunaLand.json",
                        &[("Luna Land JSON (*.json)", "*.json")],
                    );
                    self.dialog_open = false;
                    if let Some(path) = dest {
                        let safe_cfg = self.vm.config.export_sanitized();
                        if let Ok(bytes) = serde_json::to_vec_pretty(&safe_cfg) {
                            if std::fs::write(path, bytes).is_ok() {
                                self.show_notice(if en { "Backup exported." } else { "Cadangan tersimpan." });
                            }
                        }
                    }
                }
                Action::Quit => {
                    unsafe { DestroyWindow(self.hwnd) };
                    return;
                }
            }
            self.paint();
        }

        fn show_context_menu(&mut self) {
            let en = self.vm.config.is_en();
            unsafe {
                let menu = CreatePopupMenu();
                if menu.is_null() {
                    return;
                }
                let add = |id: usize, text: &str, checked: bool| {
                    let w = wide(text);
                    let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
                    AppendMenuW(menu, flags, id, w.as_ptr());
                };
                if let Some(ref rel) = self.latest_release {
                    let upd_txt = if en {
                        format!("Update Available: v{} (Install)", rel.latest_version)
                    } else {
                        format!("Update Tersedia: v{} (Pasang)", rel.latest_version)
                    };
                    add(13, &upd_txt, false);
                    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                }
                add(1, if en { "Open Luna Land" } else { "Buka Luna Land" }, false);
                add(2, if en { "Expand Island" } else { "Buka Panel Island" }, self.vm.expanded);
                add(10, if en { "Mini Mode (Double-Click)" } else { "Mode Mini (Klik 2×)" }, self.vm.peek_retracted);
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                add(3, if en { "Flush Notch Style" } else { "Gaya Flush Notch" }, self.vm.config.notch_mode);
                add(8, if en { "Compact on Maximized" } else { "Mengecil saat Maximized" }, self.vm.config.auto_peek);
                add(9, if en { "Start with Windows" } else { "Nyala saat Windows Hidup" }, self.vm.config.auto_start);
                add(4, if en { "Fullscreen Auto-Hide" } else { "Sembunyi Fullscreen" }, self.vm.config.fullscreen_auto_hide);
                add(5, if en { "Switch Language (EN / ID)" } else { "Ganti Bahasa (ID / EN)" }, false);
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                add(6, if en { "Check for Updates…" } else { "Cek Update…" }, false);
                add(12, if en { "Island Tour" } else { "Panduan Island" }, false);
                add(11, if en { "Support Developer (Trakteer)" } else { "Trakteer Developer" }, false);
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                add(7, if en { "Quit Luna Land" } else { "Keluar Luna Land" }, false);

                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                SetForegroundWindow(self.hwnd);
                self.dialog_open = true;
                let cmd = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                    pt.x,
                    pt.y,
                    0,
                    self.hwnd,
                    std::ptr::null(),
                );
                self.dialog_open = false;
                DestroyMenu(menu);

                match cmd {
                    13 => self.handle_action(Action::InstallUpdate),
                    1 => self.handle_action(Action::OpenWebApp),
                    2 => {
                        self.set_expanded(!self.vm.expanded);
                        if self.vm.expanded {
                            self.vm.pinned = true;
                            self.paint();
                        }
                    }
                    3 => self.handle_action(Action::ToggleShape),
                    10 => self.toggle_mini_mode(),
                    8 => self.handle_action(Action::ToggleAutoPeek),
                    9 => self.handle_action(Action::ToggleAutoStart),
                    4 => self.handle_action(Action::ToggleFullscreenHide),
                    5 => self.handle_action(Action::ToggleLanguage),
                    6 => {
                        self.open_tab(Tab::Settings, true);
                        self.handle_action(Action::CheckUpdate);
                    }
                    12 => self.handle_action(Action::StartTour),
                    11 => self.handle_action(Action::OpenSupport),
                    7 => self.handle_action(Action::Quit),
                    _ => {}
                }
            }
        }

        fn active_text_mut(&mut self) -> Option<&mut String> {
            match self.vm.focused_field? {
                TextFieldId::FocusCustom => Some(&mut self.vm.custom_focus_text),
                TextFieldId::TransferNote => Some(&mut self.vm.note_draft),
                TextFieldId::AiPrompt => Some(&mut self.vm.ai_prompt),
            }
        }

        fn spawn_ai_request(&mut self, display_bubble: String, api_prompt: String) {
            let en = self.vm.config.is_en();
            let provider = self.vm.config.ai_provider.clone();
            let api_key = self.vm.config.ai_api_key.clone();
            let custom_model = self.vm.config.ai_model.clone();
            self.ai_req_seq = self.ai_req_seq.wrapping_add(1);
            let seq = self.ai_req_seq;
            self.vm.ai_messages.push((true, display_bubble));
            if self.vm.ai_messages.len() > 40 {
                let drop_n = self.vm.ai_messages.len() - 40;
                self.vm.ai_messages.drain(0..drop_n);
            }
            // Build API history using full prompt for the latest turn
            let mut history = self.vm.ai_messages.clone();
            if let Some(last) = history.last_mut() {
                last.1 = api_prompt;
            }
            self.vm.ai_busy = true;
            self.vm.ai_error.clear();
            self.vm.ai_scroll = 0.0;
            self.renderer.invalidate_expanded();
            self.paint();
            let tx = self.bg_tx.clone();
            let hwnd_raw = self.hwnd as isize;
            std::thread::spawn(move || {
                let res = crate::ai_client::ask_ai_chat(&provider, &api_key, &custom_model, &history, en);
                let _ = tx.send(BgEvent::AiDone(seq, res));
                unsafe { PostMessageW(hwnd_raw as HWND, WM_BG_EVENT, 0, 0) };
            });
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut Host;
        if ptr.is_null() {
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        let host = unsafe { &mut *ptr };

        match msg {
            WM_VSYNC_TICK => {
                if host.anim_running {
                    host.on_anim_tick();
                }
                // Clear pending flag AFTER frame completes so 3K/HiDPI frames never flood the message queue
                host.vsync_pending.store(false, Ordering::Release);
                return 0;
            }
            WM_MOUSEACTIVATE => {
                let over_input = host.vm.hover_pos.is_some_and(|(mx, my)| {
                    host.hits.iter().any(|h| {
                        mx >= h.x
                            && mx <= h.x + h.w
                            && my >= h.y
                            && my <= h.y + h.h
                            && matches!(
                                h.action,
                                Action::FocusCustomField | Action::FocusNoteField | Action::FocusAiPrompt
                            )
                    })
                });
                if over_input || host.vm.focused_field.is_some() {
                    host.set_keyboard_active(true);
                    return MA_ACTIVATE;
                }
                return MA_NOACTIVATE;
            }
            WM_SETCURSOR => {
                let hand = host.vm.hover_pos.is_some_and(|(mx, my)| {
                    !host.vm.expanded
                        || host
                            .hits
                            .iter()
                            .any(|h| mx >= h.x && mx <= h.x + h.w && my >= h.y && my <= h.y + h.h)
                });
                unsafe {
                    SetCursor(LoadCursorW(
                        std::ptr::null_mut(),
                        if hand { IDC_HAND } else { IDC_ARROW },
                    ));
                }
                return 1;
            }
            WM_MOUSEMOVE => {
                if !host.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe { TrackMouseEvent(&mut tme) };
                    host.tracking_mouse = true;
                }
                let px = (lparam & 0xFFFF) as i16 as f32;
                let py = ((lparam >> 16) & 0xFFFF) as i16 as f32;
                let lx = px / host.dpi_scale;
                let ly = py / host.dpi_scale;
                if let Some((bar_x, bar_w)) = host.scrub_drag {
                    if (wparam & 0x0001) == 0 {
                        host.scrub_drag = None;
                        host.vm.scrub_preview_ratio = None;
                        unsafe { ReleaseCapture() };
                    } else if bar_w > 1.0 {
                        host.vm.scrub_preview_ratio = Some(((lx - bar_x) / bar_w).clamp(0.0, 1.0));
                    }
                    host.renderer.invalidate_expanded();
                    host.paint();
                    return 0;
                }
                if let Some((ref id, ref name, sx, sy)) = host.pending_file_drag {
                    if (wparam & 0x0001) == 0 {
                        host.pending_file_drag = None;
                    } else if (lx - sx).hypot(ly - sy) >= 6.0 {
                        let (drag_id, drag_name) = (id.clone(), name.clone());
                        host.pending_file_drag = None;
                        if let Ok(path) = materialize_named_file(&host.app.directory, &drag_id, &drag_name) {
                            host.dialog_open = true;
                            unsafe { KillTimer(hwnd, TIMER_COLLAPSE) };
                            let _ = start_file_drag_out(hwnd, &path);
                            host.dialog_open = false;
                            host.last_click = None;
                        }
                        return 0;
                    }
                }
                let inside = host.is_inside_capsule(lx, ly);
                host.vm.hover_pos = Some((lx, ly));

                if inside {
                    let newly_hovered = !host.vm.hovered_capsule;
                    host.vm.hovered_capsule = true;
                    host.open_grace_until = None;
                    host.trim_scheduled = false;
                    unsafe {
                        KillTimer(hwnd, TIMER_COLLAPSE);
                        KillTimer(hwnd, TIMER_TRIM);
                    }
                    if !host.vm.expanded && !host.vm.has_overlay() {
                        if newly_hovered {
                            if host.vm.is_mini_compact() || !host.vm.has_compact_activity() {
                                host.renderer.invalidate_compact();
                            }
                            host.paint_frame();
                            host.last_anim = Instant::now();
                            host.ensure_anim_timer(true);
                            if !host.vm.is_mini_compact() {
                                unsafe {
                                    SetTimer(hwnd, TIMER_HOVER_EXPAND, 105, None);
                                }
                            }
                        }
                    } else if host.is_spring_settled() {
                        let cur_hit = host
                            .hits
                            .iter()
                            .rposition(|h| lx >= h.x && lx <= h.x + h.w && ly >= h.y && ly <= h.y + h.h);
                        if cur_hit != host.last_hovered_hit {
                            host.last_hovered_hit = cur_hit;
                            if host.vm.expanded {
                                host.renderer.invalidate_expanded();
                            } else {
                                host.renderer.invalidate_overlay();
                            }
                            host.paint_frame();
                        }
                    }
                } else if host.vm.hovered_capsule {
                    host.vm.hovered_capsule = false;
                    host.vm.pressed_capsule = false;
                    unsafe { KillTimer(hwnd, TIMER_HOVER_EXPAND) };
                    if host.vm.expanded && !host.vm.pinned && !host.dialog_open && host.vm.focused_field.is_none() {
                        unsafe { SetTimer(hwnd, TIMER_COLLAPSE, 260, None) };
                    } else if !host.vm.expanded {
                        if host.vm.is_mini_compact() || !host.vm.has_compact_activity() {
                            host.renderer.invalidate_compact();
                        }
                        host.last_anim = Instant::now();
                        host.ensure_anim_timer(true);
                    }
                }
                return 0;
            }
            WM_MOUSELEAVE => {
                host.tracking_mouse = false;
                host.vm.hovered_capsule = false;
                host.vm.pressed_capsule = false;
                host.vm.hover_pos = None;
                host.last_hovered_hit = None;
                unsafe { KillTimer(hwnd, TIMER_HOVER_EXPAND) };
                if host.vm.expanded && !host.vm.pinned && !host.dialog_open && host.vm.focused_field.is_none() {
                    unsafe { SetTimer(hwnd, TIMER_COLLAPSE, 260, None) };
                } else if !host.vm.expanded && !host.vm.has_overlay() {
                    if host.vm.is_mini_compact() || !host.vm.has_compact_activity() {
                        host.renderer.invalidate_compact();
                    }
                    host.last_anim = Instant::now();
                    host.ensure_anim_timer(true);
                } else if host.is_spring_settled() {
                    if host.vm.expanded {
                        host.renderer.invalidate_expanded();
                    } else {
                        host.renderer.invalidate_overlay();
                    }
                    host.paint_frame();
                }
                return 0;
            }
            WM_LBUTTONDOWN => {
                let px = (lparam & 0xFFFF) as i16 as f32;
                let py = ((lparam >> 16) & 0xFFFF) as i16 as f32;
                let lx = px / host.dpi_scale;
                let ly = py / host.dpi_scale;
                unsafe {
                    KillTimer(hwnd, TIMER_HOVER_EXPAND);
                    KillTimer(hwnd, TIMER_SINGLE_CLICK);
                }
                // Handle SeekBar before double-click detection so rapid seeks never collapse to mini-mode
                if host.vm.expanded && host.vm.media.duration.is_finite() && host.vm.media.duration > 0.0 {
                    if let Some(hit) = host
                        .hits
                        .iter()
                        .rev()
                        .find(|h| lx >= h.x && lx <= h.x + h.w && ly >= h.y && ly <= h.y + h.h)
                        .cloned()
                    {
                        if matches!(hit.action, Action::SeekBar) && hit.w > 9.0 {
                            let bar_x = hit.x + 4.0;
                            let bar_w = hit.w - 8.0;
                            host.scrub_drag = Some((bar_x, bar_w));
                            host.last_click = None;
                            unsafe { SetCapture(hwnd) };
                            host.vm.scrub_preview_ratio = Some(((lx - bar_x) / bar_w).clamp(0.0, 1.0));
                            host.renderer.invalidate_expanded();
                            host.paint();
                            return 0;
                        }
                    }
                }
                let mut cur = POINT { x: 0, y: 0 };
                unsafe { GetCursorPos(&mut cur) };
                let now = Instant::now();
                let is_screen_dblclk = host.last_click.is_some_and(|(t, sx, sy)| {
                    now.duration_since(t) <= Duration::from_millis(420)
                        && (cur.x - sx).abs() <= 14
                        && (cur.y - sy).abs() <= 14
                });
                if is_screen_dblclk {
                    host.handle_double_click(lx, ly);
                    return 0;
                }
                host.last_click = Some((now, cur.x, cur.y));
                host.pending_file_drag = None;
                if host.vm.expanded {
                    if let Some(hit) = host
                        .hits
                        .iter()
                        .rev()
                        .find(|h| lx >= h.x && lx <= h.x + h.w && ly >= h.y && ly <= h.y + h.h)
                        .cloned()
                    {
                        if let Action::OpenFile(id, name) = hit.action {
                            host.pending_file_drag = Some((id, name, lx, ly));
                        }
                    }
                } else if !host.vm.has_overlay() && host.is_inside_capsule(lx, ly) {
                    host.vm.pressed_capsule = true;
                    host.last_anim = Instant::now();
                    host.ensure_anim_timer(true);
                }
                return 0;
            }
            WM_LBUTTONDBLCLK => {
                let px = (lparam & 0xFFFF) as i16 as f32;
                let py = ((lparam >> 16) & 0xFFFF) as i16 as f32;
                let lx = px / host.dpi_scale;
                let ly = py / host.dpi_scale;
                if host.vm.expanded && host.vm.media.duration.is_finite() && host.vm.media.duration > 0.0 {
                    if let Some(hit) = host
                        .hits
                        .iter()
                        .rev()
                        .find(|h| lx >= h.x && lx <= h.x + h.w && ly >= h.y && ly <= h.y + h.h)
                        .cloned()
                    {
                        if matches!(hit.action, Action::SeekBar) && hit.w > 9.0 {
                            let bar_x = hit.x + 4.0;
                            let bar_w = hit.w - 8.0;
                            host.scrub_drag = Some((bar_x, bar_w));
                            unsafe { SetCapture(hwnd) };
                            host.vm.scrub_preview_ratio = Some(((lx - bar_x) / bar_w).clamp(0.0, 1.0));
                            host.renderer.invalidate_expanded();
                            host.paint();
                            return 0;
                        }
                    }
                }
                host.handle_double_click(lx, ly);
                return 0;
            }
            WM_LBUTTONUP => {
                host.pending_file_drag = None;
                let px = (lparam & 0xFFFF) as i16 as f32;
                let py = ((lparam >> 16) & 0xFFFF) as i16 as f32;
                let lx = px / host.dpi_scale;
                let ly = py / host.dpi_scale;
                if let Some((bar_x, bar_w)) = host.scrub_drag.take() {
                    unsafe { ReleaseCapture() };
                    host.vm.scrub_preview_ratio = None;
                    if bar_w > 1.0 && host.vm.media.duration.is_finite() && host.vm.media.duration > 0.0 {
                        let r = ((lx - bar_x) / bar_w).clamp(0.0, 1.0);
                        let target_sec = (r as f64) * host.vm.media.duration;
                        if target_sec.is_finite() {
                            host.media_clock.jump_to(target_sec, Instant::now());
                            host.vm.media.position = target_sec;
                            host.vm.lyric_active_idx = host.vm.current_lyric_info().map(|(i, _, _)| i);
                            host.vm.lyric_scroll = 0.0;
                            host.sync_lyric_pill_width();
                            crate::win_media::seek_media(target_sec);
                        }
                    }
                    host.renderer.invalidate_expanded();
                    host.renderer.invalidate_compact();
                    host.paint();
                    return 0;
                }
                let was_pressed = host.vm.pressed_capsule;
                host.vm.pressed_capsule = false;
                if host.ignore_next_lbuttonup {
                    host.ignore_next_lbuttonup = false;
                    return 0;
                }

                if let Some(hit) = host
                    .hits
                    .iter()
                    .rev()
                    .find(|h| lx >= h.x && lx <= h.x + h.w && ly >= h.y && ly <= h.y + h.h)
                    .cloned()
                {
                    host.handle_action(hit.action);
                    return 0;
                }
                if !host.vm.expanded && (was_pressed || host.is_inside_capsule(lx, ly)) {
                    if host.voice_recorder.is_some() {
                        host.toggle_voice_type();
                    } else if host.vm.tour_step.is_some() || host.vm.update_banner.is_some() {
                    } else if host.vm.toast.is_some() {
                        host.vm.toast = None;
                        host.toast_until = None;
                        host.set_expanded(true);
                    } else {
                        unsafe { SetTimer(hwnd, TIMER_SINGLE_CLICK, 230, None) };
                    }
                } else if host.vm.focused_field.is_some() {
                    host.vm.focused_field = None;
                    host.set_keyboard_active(false);
                    host.paint();
                }
                return 0;
            }
            WM_RBUTTONUP => {
                host.show_context_menu();
                return 0;
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam >> 16) as i16) as i32;
                if !host.vm.expanded {
                    if delta > 0 {
                        host.handle_action(Action::VolUp);
                    } else {
                        host.handle_action(Action::VolDown);
                    }
                } else {
                    let shift = unsafe { (GetKeyState(0x10) as u16 & 0x8000) != 0 };
                    let over_nav = host.vm.hover_pos.is_some_and(|(_, ly)| ly <= 44.0);
                    if shift || over_nav {
                        let next = host.vm.active_tab.next(if delta > 0 { -1 } else { 1 });
                        host.handle_action(Action::SelectTab(next));
                    } else if host.vm.active_tab == Tab::Ai {
                        host.vm.ai_scroll = (host.vm.ai_scroll + (delta as f32 / 120.0) * 38.0).clamp(0.0, 2400.0);
                        host.renderer.invalidate_expanded();
                        host.paint_frame();
                    } else {
                        let max_scroll = match host.vm.active_tab {
                            Tab::Notifications => {
                                (host.vm.notifications.len() as f32 * 76.0 - 8.0 - 234.0).max(0.0)
                            }
                            Tab::Transfer => {
                                if host.vm.transfer_sub == 0 {
                                    (host.vm.files.len().saturating_sub(3) as f32 * 38.0).max(0.0)
                                } else {
                                    (host.vm.notes.len().saturating_sub(3) as f32 * 30.0).max(0.0)
                                }
                            }
                            Tab::Controls => match host.vm.control_sub {
                                1 => (host.vm.audio_outputs.len().saturating_sub(3) as f32 * 34.0).max(0.0),
                                2 => (host.vm.voice_history.len().saturating_sub(3) as f32 * 30.0).max(0.0),
                                3 => (host.vm.clips.len().saturating_sub(3) as f32 * 30.0).max(0.0),
                                4 => (host.vm.downloads.len().saturating_sub(3) as f32 * 32.0).max(0.0),
                                _ => 0.0,
                            },
                            _ => 0.0,
                        };
                        host.vm.scroll_y = (host.vm.scroll_y - (delta as f32 / 120.0) * 32.0).clamp(0.0, max_scroll);
                        host.renderer.invalidate_expanded();
                        host.paint_frame();
                    }
                }
                return 0;
            }
            WM_DROPFILES => {
                let hdrop = wparam as HDROP;
                let count = unsafe { DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0) };
                let mut paths = Vec::new();
                for i in 0..count {
                    let len = unsafe { DragQueryFileW(hdrop, i, std::ptr::null_mut(), 0) } as usize;
                    if len > 0 {
                        let mut buf = vec![0u16; len + 1];
                        unsafe { DragQueryFileW(hdrop, i, buf.as_mut_ptr(), (len + 1) as u32) };
                        paths.push(PathBuf::from(String::from_utf16_lossy(&buf[..len])));
                    }
                }
                unsafe { DragFinish(hdrop) };
                if !paths.is_empty() {
                    host.open_tab(Tab::Transfer, false);
                    let share = host.vm.pairing_key.is_some();
                    let mut ok = 0usize;
                    for p in paths {
                        if p.is_file() && add_local_file(&host.app, &p, share).is_ok() {
                            ok += 1;
                        }
                    }
                    if ok > 0 {
                        host.sync_library_from_shared(false);
                        let en = host.vm.config.is_en();
                        host.show_notice(if en {
                            format!("{ok} dropped file(s) added.")
                        } else {
                            format!("{ok} file ditambahkan.")
                        });
                    }
                }
                return 0;
            }
            WM_KEYDOWN => {
                let vk = wparam as u32;
                if vk == 0x1B {
                    if host.vm.focused_field.is_some() {
                        host.vm.focused_field = None;
                        host.set_keyboard_active(false);
                        host.paint();
                    } else if host.vm.tour_step.is_some() {
                        host.handle_action(Action::TourSkip);
                    } else if host.vm.update_banner.as_ref().is_some_and(|b| b.downloading.is_none()) {
                        host.handle_action(Action::DismissUpdateBanner);
                    } else if host.vm.expanded {
                        host.set_expanded(false);
                    }
                    return 0;
                }
                if vk == 0x09 {
                    let ctrl = unsafe { (GetKeyState(0x11) as u16 & 0x8000) != 0 };
                    let shift = unsafe { (GetKeyState(0x10) as u16 & 0x8000) != 0 };
                    if ctrl && host.vm.expanded {
                        let next = host.vm.active_tab.next(if shift { -1 } else { 1 });
                        host.handle_action(Action::SelectTab(next));
                        return 0;
                    }
                }
                if vk == 0x0D {
                    match host.vm.focused_field {
                        Some(TextFieldId::FocusCustom) => host.handle_action(Action::ApplyCustomFocus),
                        Some(TextFieldId::TransferNote) => host.handle_action(Action::SendNote),
                        Some(TextFieldId::AiPrompt) => host.handle_action(Action::SendAiPrompt),
                        None => {}
                    }
                    return 0;
                }
                if vk == 0x56 {
                    let ctrl = unsafe { (GetKeyState(0x11) as u16 & 0x8000) != 0 };
                    if ctrl {
                        if let Some(field) = host.vm.focused_field {
                            if let Some(clip) = clipboard_get_text() {
                                let limit = match field {
                                    TextFieldId::FocusCustom => 3,
                                    TextFieldId::TransferNote => 4000,
                                    TextFieldId::AiPrompt => 2000,
                                };
                                if let Some(buf) = host.active_text_mut() {
                                    for ch in clip.chars() {
                                        if buf.len() >= limit {
                                            break;
                                        }
                                        let mapped = match ch {
                                            '\r' => continue,
                                            '\n' | '\t' => ' ',
                                            c if c.is_control() => continue,
                                            c => c,
                                        };
                                        if matches!(field, TextFieldId::FocusCustom) && !mapped.is_ascii_digit() {
                                            continue;
                                        }
                                        if buf.len() + mapped.len_utf8() <= limit {
                                            buf.push(mapped);
                                        }
                                    }
                                    host.renderer.invalidate_expanded();
                                    host.paint();
                                }
                            }
                            return 0;
                        }
                    }
                }
                return 0;
            }
            WM_CHAR => {
                if let Some(field) = host.vm.focused_field {
                    let code = wparam as u32;
                    if code == 8 {
                        if let Some(buf) = host.active_text_mut() {
                            buf.pop();
                            host.paint();
                        }
                    } else if let Some(ch) = char::from_u32(code) {
                        if !ch.is_control() {
                            let allowed = match field {
                                TextFieldId::FocusCustom => ch.is_ascii_digit(),
                                _ => true,
                            };
                            let limit = match field {
                                TextFieldId::FocusCustom => 3,
                                TextFieldId::TransferNote => 4000,
                                TextFieldId::AiPrompt => 2000,
                            };
                            if allowed {
                                if let Some(buf) = host.active_text_mut() {
                                    if buf.len() < limit {
                                        buf.push(ch);
                                        host.paint();
                                    }
                                }
                            }
                        }
                    }
                }
                return 0;
            }
            WM_TIMER => {
                match wparam {
                    TIMER_SECOND => host.on_second_tick(),
                    TIMER_PEEK => host.update_peek_state(),
                    TIMER_HOVER_EXPAND => {
                        unsafe { KillTimer(hwnd, TIMER_HOVER_EXPAND) };
                        if host.vm.hovered_capsule
                            && !host.vm.expanded
                            && !host.vm.is_mini_compact()
                            && !host.vm.has_overlay()
                        {
                            host.set_expanded(true);
                        }
                    }
                    TIMER_SINGLE_CLICK => {
                        unsafe { KillTimer(hwnd, TIMER_SINGLE_CLICK) };
                        if !host.vm.expanded && !host.vm.has_overlay() {
                            host.set_expanded(true);
                        }
                    }
                    TIMER_TOUR_START => {
                        unsafe { KillTimer(hwnd, TIMER_TOUR_START) };
                        if (!host.vm.config.onboarded || host.vm.config.last_seen_version != APP_VERSION)
                            && !host.vm.expanded
                            && !host.hidden_for_fullscreen
                            && host.vm.tour_step.is_none()
                        {
                            host.vm.peek_retracted = false;
                            host.vm.tour_step = Some(0);
                            host.renderer.invalidate_overlay();
                            host.last_anim = Instant::now();
                            host.ensure_anim_timer(true);
                            host.paint_frame();
                        }
                    }
                    TIMER_AUTO_UPDATE => {
                        unsafe { SetTimer(hwnd, TIMER_AUTO_UPDATE, 14_400_000, None) };
                        host.start_auto_update_check();
                    }
                    TIMER_COLLAPSE => {
                        unsafe { KillTimer(hwnd, TIMER_COLLAPSE) };
                        let grace_active = host.open_grace_until.is_some_and(|u| Instant::now() < u);
                        if !host.vm.hovered_capsule && !host.vm.pinned && !grace_active && !host.dialog_open && host.vm.focused_field.is_none() {
                            host.set_expanded(false);
                        }
                    }
                    TIMER_TRIM => {
                        unsafe { KillTimer(hwnd, TIMER_TRIM) };
                        host.trim_scheduled = false;
                        if !host.vm.expanded
                            && !host.vm.hovered_capsule
                            && !host.vm.pressed_capsule
                            && !host.vm.has_overlay()
                            && host.is_spring_settled()
                        {
                            host.keep_full_canvas = false;
                            host.release_dib_cache();
                            if host.vm.media.playing {
                                host.renderer.drop_inactive_caches();
                            } else {
                                host.renderer.compact_buffers();
                            }
                            host.paint_frame();
                            trim_working_set();
                        }
                    }
                    _ => {}
                }
                return 0;
            }
            WM_TRAY => {
                let ev = (lparam & 0xFFFF) as u32;
                if ev == WM_RBUTTONUP {
                    host.show_context_menu();
                } else if ev == WM_LBUTTONUP {
                    if host.vm.expanded {
                        host.set_expanded(false);
                    } else {
                        host.set_expanded(true);
                        host.open_grace_until = Some(Instant::now() + Duration::from_millis(4500));
                        host.paint();
                    }
                }
                return 0;
            }
            WM_BG_EVENT => {
                host.handle_bg_events();
                return 0;
            }
            WM_HUD_KEY => {
                match wparam as u32 {
                    0xAF => host.handle_action(Action::VolUp),
                    0xAE => host.handle_action(Action::VolDown),
                    0xAD => host.handle_action(Action::VolMute),
                    _ => {}
                }
                if host.vm.config.hud_osd {
                    let _ = suppress_legacy_osd_window();
                }
                return 0;
            }
            WM_OSD_INTERCEPTED => {
                if host.vm.config.hud_osd {
                    let _ = suppress_legacy_osd_window();
                    let showing_bright = matches!(host.vm.hud, Some(HudKind::Brightness { .. }));
                    if !showing_bright {
                        if let Some((v, m)) = win_audio::get_master_volume() {
                            let cur = ((v * 100.0).round() as u8, m);
                            if host.last_volume != Some(cur) {
                                host.last_volume = Some(cur);
                                host.show_hud(HudKind::Volume { pct: cur.0, muted: cur.1 }, 1800);
                            }
                        }
                    }
                }
                return 0;
            }
            WM_AGENT_IPC => {
                host.drain_agent_queue();
                return 0;
            }
            WM_FOREGROUND_CHANGED => {
                let fg = unsafe { GetForegroundWindow() };
                if fg != hwnd && !fg.is_null() {
                    if host.keyboard_active || host.vm.focused_field.is_some() {
                        host.vm.focused_field = None;
                        host.set_keyboard_active(false);
                    }
                    let grace_active = host.open_grace_until.is_some_and(|u| Instant::now() < u);
                    if host.vm.expanded
                        && !host.vm.pinned
                        && !grace_active
                        && !host.dialog_open
                        && host.scrub_drag.is_none()
                        && !host.is_cursor_near_capsule(6.0)
                    {
                        host.set_expanded(false);
                        return 0;
                    }
                }
                host.sync_fullscreen_and_zorder();
                host.update_peek_state();
                return 0;
            }
            WM_MEDIA_CHANGED => {
                host.spawn_media_poll();
                return 0;
            }
            WM_WINDOWPOSCHANGING => {
                if !host.hidden_for_fullscreen && !host.dialog_open && lparam != 0 {
                    let wp = unsafe { &mut *(lparam as *mut WINDOWPOS) };
                    if (wp.flags & SWP_NOZORDER) == 0 && wp.hwndInsertAfter != HWND_TOPMOST {
                        wp.hwndInsertAfter = HWND_TOPMOST;
                    }
                }
                return 0;
            }
            WM_ACTIVATE => {
                if (wparam & 0xFFFF) == 0 && (host.keyboard_active || host.vm.focused_field.is_some()) {
                    host.vm.focused_field = None;
                    host.set_keyboard_active(false);
                    host.ensure_topmost();
                    let grace_active = host.open_grace_until.is_some_and(|u| Instant::now() < u);
                    if host.vm.expanded
                        && !host.vm.pinned
                        && !grace_active
                        && !host.dialog_open
                        && !host.is_cursor_near_capsule(6.0)
                    {
                        unsafe { SetTimer(hwnd, TIMER_COLLAPSE, 160, None) };
                    } else {
                        host.paint();
                    }
                }
                return 0;
            }
            WM_HOTKEY => {
                if host.dialog_open {
                    return 0;
                }
                if wparam == HOTKEY_VOICE as usize {
                    host.toggle_voice_type();
                } else if wparam == HOTKEY_AI as usize {
                    host.hidden_for_fullscreen = false;
                    unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
                    host.ensure_topmost();
                    host.open_tab(Tab::Ai, true);
                    if !host.vm.config.ai_api_key.trim().is_empty() {
                        host.vm.focused_field = Some(TextFieldId::AiPrompt);
                        host.set_keyboard_active(true);
                    }
                    host.paint();
                }
                return 0;
            }
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                host.refresh_target_monitor(true);
                host.sync_fullscreen_and_zorder();
                return 0;
            }
            WM_POWERBROADCAST => {
                let ev = wparam as u32;
                if ev == PBT_APMRESUMEAUTOMATIC || ev == PBT_APMRESUMESUSPEND {
                    host.hidden_for_fullscreen = false;
                    host.refresh_target_monitor(true);
                    if host.vm.direct_ap.is_none() {
                        let (addrs, pref) = crate::shared::detect_lan_networks();
                        host.vm.addresses = addrs.into_iter().map(|a| a.to_string()).collect();
                        host.vm.selected_ip = pref
                            .map(|a| a.to_string())
                            .or_else(|| host.vm.addresses.first().cloned());
                        if host.vm.pairing_key.is_some() {
                            host.rebuild_qr();
                        }
                    }
                    unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
                    host.ensure_topmost();
                } else if ev == PBT_APMPOWERSTATUSCHANGE {
                    host.check_charger_event();
                } else if ev == PBT_POWERSETTINGCHANGE && lparam != 0 {
                    let pbs = unsafe { &*(lparam as *const POWERBROADCAST_SETTING) };
                    let g = pbs.PowerSetting;
                    let b = GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS;
                    if g.data1 == b.data1
                        && g.data2 == b.data2
                        && g.data3 == b.data3
                        && g.data4 == b.data4
                        && pbs.DataLength >= 4
                    {
                        let bytes = unsafe { std::slice::from_raw_parts(pbs.Data.as_ptr(), 4) };
                        let pct = u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]).min(100) as u8;
                        if host.last_brightness.is_none() {
                            host.last_brightness = Some(pct);
                        } else if host.last_brightness != Some(pct) {
                            host.last_brightness = Some(pct);
                            if host.vm.config.hud_osd {
                                let _ = suppress_legacy_osd_window();
                                host.show_hud(HudKind::Brightness { pct }, 2000);
                            }
                        }
                    }
                }
                return 1;
            }
            WM_OPEN_APP => {
                crate::app_win::open_or_focus(host.app.clone());
                return 0;
            }
            WM_TOGGLE_ISLAND => {
                host.hidden_for_fullscreen = false;
                unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
                host.ensure_topmost();
                if host.vm.expanded {
                    host.set_expanded(false);
                } else {
                    host.set_expanded(true);
                    host.open_grace_until = Some(Instant::now() + Duration::from_millis(4500));
                    host.paint();
                }
                return 0;
            }
            WM_DPICHANGED => {
                let new_dpi = (wparam & 0xFFFF) as f32;
                if new_dpi > 0.0 {
                    host.dpi_scale = (new_dpi / 96.0).clamp(0.75, 4.0);
                    host.release_dib_cache();
                    host.renderer.invalidate_all();
                    host.paint();
                }
                return 0;
            }
            0x0215 => {
                // WM_CAPTURECHANGED: release scrub state if another window stole mouse capture
                host.cancel_scrub_drag(false);
                host.paint();
                return 0;
            }
            WM_QUIT_ALL => {
                unsafe { DestroyWindow(hwnd) };
                return 0;
            }
            WM_DESTROY => {
                host.cancel_scrub_drag(true);
                if host.voice_hotkey_registered {
                    unsafe { let _ = UnregisterHotKey(hwnd, HOTKEY_VOICE); }
                    host.voice_hotkey_registered = false;
                }
                if host.ai_hotkey_registered {
                    unsafe { let _ = UnregisterHotKey(hwnd, HOTKEY_AI); }
                    host.ai_hotkey_registered = false;
                }
                host.remove_tray_icon();
                unsafe { PostQuitMessage(0) };
                return 0;
            }
            other => {
                let tb_msg = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
                if tb_msg != 0 && other == tb_msg {
                    host.tray_added = false;
                    let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
                    host.add_tray_icon(hinst);
                    host.refresh_target_monitor(true);
                    host.ensure_topmost();
                    return 0;
                }
            }
        }

        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

#[cfg(windows)]
pub use imp::{
    focus_existing_app, notify_agent_ipc, quit_island_from_app, run, toggle_island_from_app,
    wait_for_previous_instance_exit,
};

#[cfg(not(windows))]
pub fn toggle_island_from_app() {}
#[cfg(not(windows))]
pub fn quit_island_from_app() {}
#[cfg(not(windows))]
pub fn wait_for_previous_instance_exit(_max_wait_ms: u64) {}
#[cfg(not(windows))]
pub fn notify_agent_ipc() {}

#[cfg(not(windows))]
pub fn focus_existing_app() -> bool {
    false
}
#[cfg(not(windows))]
pub fn run(_app: crate::shared::Shared, _open_app_on_start: bool) -> std::io::Result<()> {
    Ok(())
}

pub fn render_preview_suite(out_dir: &std::path::Path) -> std::io::Result<()> {
    use crate::island_ui::{
        ACTIVE_H, ACTIVE_W, DownloadView, HUD_H, HUD_W, HudKind, IslandRenderer, IslandViewModel,
        PingStatus, ShelfFileView, Tab, UpdateStatus,
    };
    use crate::state::UiConfig;
    use crate::updater::UpdateCheckResult;
    use crate::win_media::MediaSnapshot;
    use crate::win_system::{MemoryMetrics, SystemStats};
    use qrcode::QrCode;

    std::fs::create_dir_all(out_dir)?;
    let mut renderer = IslandRenderer::new();
    let mut hits = Vec::new();
    let mut cfg = UiConfig::default();
    cfg.language = "id".into();
    cfg.glass_theme = "ambient".into();
    let mut vm = IslandViewModel::new(cfg);
    vm.memory = MemoryMetrics { private_bytes: 3_600_000, working_set_bytes: 7_200_000, private_mb: 3.5, working_set_mb: 0.6 };
    vm.battery_pct = Some(88);
    vm.battery_charging = true;
    vm.mic_muted = Some(false);

    // 10 distinct stylized album cover palettes so every feature shot glows in a unique Ambient color
    let make_cover = |idx: usize| -> (u32, u32, Vec<u8>) {
        const PALETTES: &[((f32, f32, f32), (f32, f32, f32), (f32, f32, f32))] = &[
            ((24.0, 178.0, 128.0), (14.0, 74.0, 62.0), (148.0, 245.0, 206.0)),  // 0: Emerald
            ((232.0, 48.0, 68.0), (108.0, 18.0, 42.0), (255.0, 164.0, 140.0)),  // 1: Crimson
            ((42.0, 118.0, 242.0), (24.0, 44.0, 128.0), (142.0, 208.0, 255.0)), // 2: Sapphire
            ((156.0, 74.0, 242.0), (62.0, 24.0, 118.0), (222.0, 168.0, 255.0)), // 3: Violet
            ((242.0, 148.0, 36.0), (124.0, 52.0, 18.0), (255.0, 218.0, 126.0)), // 4: Amber Gold
            ((226.0, 58.0, 152.0), (96.0, 22.0, 76.0), (255.0, 164.0, 214.0)),  // 5: Rose Magenta
            ((22.0, 186.0, 198.0), (16.0, 68.0, 88.0), (148.0, 242.0, 248.0)),  // 6: Oceanic Teal
            ((244.0, 94.0, 66.0), (118.0, 34.0, 46.0), (255.0, 192.0, 154.0)),  // 7: Coral Sunset
            ((86.0, 98.0, 244.0), (32.0, 36.0, 124.0), (176.0, 186.0, 255.0)),  // 8: Royal Indigo
            ((64.0, 202.0, 114.0), (22.0, 82.0, 54.0), (182.0, 250.0, 196.0)),  // 9: Mint Jade
        ];
        let (c1, c2, hi) = PALETTES[idx % PALETTES.len()];
        let w = 96u32;
        let h = 96u32;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        for py in 0..h {
            let v = py as f32 / (h - 1) as f32;
            for px in 0..w {
                let u = px as f32 / (w - 1) as f32;
                let diag = (u * 0.55 + v * 0.45).clamp(0.0, 1.0);
                let dx = u - 0.32;
                let dy = v - 0.30;
                let orb = (1.0 - (dx * dx + dy * dy).sqrt() * 2.1).clamp(0.0, 1.0).powi(2);
                let ring_d = ((u - 0.5).hypot(v - 0.5) - 0.28).abs();
                let ring = (1.0 - ring_d * 24.0).clamp(0.0, 1.0) * 0.22;
                let r = (c1.0 * (1.0 - diag) + c2.0 * diag + hi.0 * (orb * 0.42 + ring)).clamp(0.0, 255.0) as u8;
                let g = (c1.1 * (1.0 - diag) + c2.1 * diag + hi.1 * (orb * 0.42 + ring)).clamp(0.0, 255.0) as u8;
                let b = (c1.2 * (1.0 - diag) + c2.2 * diag + hi.2 * (orb * 0.42 + ring)).clamp(0.0, 255.0) as u8;
                let i = ((py * w + px) * 4) as usize;
                buf[i] = r;
                buf[i + 1] = g;
                buf[i + 2] = b;
                buf[i + 3] = 255;
            }
        }
        (w, h, buf)
    };

    let mut pal_idx = 0usize;
    let mut save_shot = |renderer: &mut IslandRenderer, vm: &mut IslandViewModel, hits: &mut Vec<_>, name: &str, rotate_ambient: bool| -> std::io::Result<()> {
        if rotate_ambient {
            vm.config.glass_theme = "ambient".into();
            vm.album_rgba = Some(make_cover(pal_idx));
            vm.sync_album_accent_target(true);
            pal_idx = (pal_idx + 1) % 10;
        }
        renderer.invalidate_all();
        let (pm, _, _) = renderer.render(vm, 2.0, hits);
        let w = pm.width();
        let h = pm.height();
        let pad = 32u32;
        let cw = w + pad * 2;
        let ch = h + pad * 2;
        let mut out = vec![0u8; (cw * ch * 4) as usize];
        for px in out.chunks_exact_mut(4) {
            px[0] = 255;
            px[1] = 255;
            px[2] = 255;
            px[3] = 255;
        }
        let src = pm.data();
        for y in 0..h {
            for x in 0..w {
                let si = ((y * w + x) * 4) as usize;
                let di = (((y + pad) * cw + (x + pad)) * 4) as usize;
                let a = src[si + 3] as f32 / 255.0;
                let inv = 1.0 - a;
                out[di] = (src[si] as f32 + out[di] as f32 * inv).clamp(0.0, 255.0) as u8;
                out[di + 1] = (src[si + 1] as f32 + out[di + 1] as f32 * inv).clamp(0.0, 255.0) as u8;
                out[di + 2] = (src[si + 2] as f32 + out[di + 2] as f32 * inv).clamp(0.0, 255.0) as u8;
                out[di + 3] = 255;
            }
        }
        image::save_buffer(out_dir.join(name), &out, cw, ch, image::ColorType::Rgba8)
            .map_err(std::io::Error::other)
    };

    vm.clock_text = "13:40".into();
    save_shot(&mut renderer, &mut vm, &mut hits, "01-idle-pill.png", true)?;

    let cover_w = 96u32;
    let cover_h = 96u32;
    let mut cover = vec![0u8; (cover_w * cover_h * 4) as usize];
    for py in 0..cover_h {
        let v = py as f32 / (cover_h - 1) as f32;
        for px in 0..cover_w {
            let u = px as f32 / (cover_w - 1) as f32;
            let in_frame = u > 0.14 && u < 0.86 && v > 0.14 && v < 0.86;
            let (r, g, b) = if !in_frame {
                (238u8, 236u8, 228u8)
            } else if v < 0.52 {
                let t = (v - 0.14) / 0.38;
                (
                    (18.0 + 30.0 * t) as u8,
                    (118.0 + 62.0 * t) as u8,
                    (92.0 + 38.0 * t) as u8,
                )
            } else {
                let t = (v - 0.52) / 0.34;
                (
                    (28.0 + 18.0 * (1.0 - t)) as u8,
                    (36.0 + 20.0 * (1.0 - t)) as u8,
                    (34.0 + 16.0 * (1.0 - t)) as u8,
                )
            };
            let i = ((py * cover_w + px) * 4) as usize;
            cover[i] = r;
            cover[i + 1] = g;
            cover[i + 2] = b;
            cover[i + 3] = 255;
        }
    }
    vm.album_rgba = Some((cover_w, cover_h, cover));
    vm.media = MediaSnapshot {
        available: true,
        title: "Nights".into(),
        artist: "Frank Ocean".into(),
        app: "Spotify.exe".into(),
        position: 98.0,
        duration: 307.0,
        playing: true,
        ..Default::default()
    };
    vm.sync_album_accent_target(true);
    vm.lyrics = vec![
        crate::state::LyricLine { seconds: 90.0, text: "Round your city, round the clock".into(), words: Vec::new() },
        crate::state::LyricLine { seconds: 96.0, text: "Everybody needs you right here now".into(), words: Vec::new() },
        crate::state::LyricLine { seconds: 102.0, text: "No, you can't make everybody equal".into(), words: Vec::new() },
    ];
    vm.lyric_active_idx = Some(1);
    vm.lyric_prev_idx = Some(0);
    vm.lyric_prev_text = "Round your city, round the clock".into();
    vm.lyric_scroll = 0.0;
    vm.lyric_anim = 1.0;
    vm.lyric_pill_w = renderer.measure_lyric_pill_w("Everybody needs you right here now", 2.0);
    vm.eq_phase = 1.4;
    let (lw_p, lh_p) = vm.compact_base_size();
    vm.cur_w = lw_p;
    vm.cur_h = lh_p;
    vm.cur_r = lh_p * 0.5;
    save_shot(&mut renderer, &mut vm, &mut hits, "02-media-pill.png", true)?;

    let saved_lyrics = vm.lyrics.clone();
    vm.lyrics = vec![
        crate::state::LyricLine { seconds: 90.0, text: "一群嗜血的蚂蚁被腐肉所吸引".into(), words: Vec::new() },
        crate::state::LyricLine { seconds: 96.0, text: "为你弹奏肖邦的夜曲".into(), words: Vec::new() },
        crate::state::LyricLine { seconds: 102.0, text: "纪念我死去的爱情".into(), words: Vec::new() },
    ];
    vm.lyric_pill_w = renderer.measure_lyric_pill_w("为你弹奏肖邦的夜曲", 2.0);
    let (cw_m, ch_m) = vm.compact_base_size();
    vm.cur_w = cw_m;
    vm.cur_h = ch_m;
    vm.cur_r = ch_m * 0.5;
    save_shot(&mut renderer, &mut vm, &mut hits, "02g-mandarin-pill.png", true)?;
    vm.lyrics = saved_lyrics;
    vm.lyric_pill_w = renderer.measure_lyric_pill_w("Everybody needs you right here now", 2.0);

    vm.peek_retracted = true;
    let (mw, mh) = vm.compact_base_size();
    vm.cur_w = mw;
    vm.cur_h = mh;
    vm.cur_r = mh * 0.5;
    vm.cur_y = 0.0;
    save_shot(&mut renderer, &mut vm, &mut hits, "02b-mini-pill.png", true)?;

    let saved_media = vm.media.clone();
    vm.media = MediaSnapshot::default();
    let (iw, ih) = vm.compact_base_size();
    vm.cur_w = iw;
    vm.cur_h = ih;
    vm.cur_r = ih * 0.5;
    vm.cur_y = 0.0;
    save_shot(&mut renderer, &mut vm, &mut hits, "02c-mini-idle.png", true)?;
    vm.peek_retracted = false;
    vm.cur_y = 4.0;

    vm.hud = Some(HudKind::Volume { pct: 72, muted: false });
    vm.cur_w = HUD_W;
    vm.cur_h = HUD_H;
    vm.cur_r = 18.0;
    save_shot(&mut renderer, &mut vm, &mut hits, "02d-hud-volume.png", true)?;

    vm.hud = Some(HudKind::Charger { pct: 86, charging: true });
    save_shot(&mut renderer, &mut vm, &mut hits, "02e-hud-charger.png", true)?;
    vm.hud = None;

    vm.downloads = vec![DownloadView {
        name: "Luna-Land-v0.3.zip.crdownload".into(),
        bytes: 84_200_000,
        speed_bps: 14_800_000,
    }];
    vm.cur_w = ACTIVE_W;
    vm.cur_h = ACTIVE_H;
    vm.cur_r = 18.0;
    save_shot(&mut renderer, &mut vm, &mut hits, "02f-live-download.png", true)?;
    vm.downloads.clear();
    vm.media = saved_media;

    vm.expanded = true;
    vm.content_alpha = 1.0;
    vm.active_tab = Tab::Music;
    let (ew, eh, er) = vm.expanded_size();
    vm.cur_w = ew;
    vm.cur_h = eh;
    vm.cur_r = er;
    save_shot(&mut renderer, &mut vm, &mut hits, "03-expanded-music.png", true)?;

    vm.active_tab = Tab::Transfer;
    let (ew, eh, er) = vm.expanded_size();
    vm.cur_w = ew;
    vm.cur_h = eh;
    vm.cur_r = er;
    vm.pairing_key = Some("abcdef0123456789".into());
    vm.selected_ip = Some("192.168.1.24".into());
    vm.addresses = vec!["192.168.1.24".into(), "172.20.10.2".into()];
    vm.phone_port = 51820;
    if let Ok(code) = QrCode::new(b"http://192.168.1.24:51820/abcdef0123456789/") {
        vm.qr_side = code.width();
        vm.qr_cells = code.to_colors().iter().map(|&c| c == qrcode::Color::Dark).collect();
    }
    vm.files = vec![
        ShelfFileView { id: "1".into(), name: "Design-Spec-v2.pdf".into(), bytes: 2_450_000, incoming: false, shared: true },
        ShelfFileView { id: "2".into(), name: "IMG_4821.HEIC".into(), bytes: 4_120_000, incoming: true, shared: false },
    ];
    save_shot(&mut renderer, &mut vm, &mut hits, "04-expanded-transfer.png", true)?;

    vm.active_tab = Tab::Focus;
    let (ew, eh, er) = vm.expanded_size();
    vm.cur_w = ew;
    vm.cur_h = eh;
    vm.cur_r = er;
    vm.timer_seconds = 19 * 60 + 42;
    vm.timer_running = true;
    save_shot(&mut renderer, &mut vm, &mut hits, "05-expanded-focus.png", true)?;

    vm.active_tab = Tab::Capture;
    let (ew, eh, er) = vm.expanded_size();
    vm.cur_w = ew;
    vm.cur_h = eh;
    vm.cur_r = er;
    save_shot(&mut renderer, &mut vm, &mut hits, "05b-expanded-capture.png", true)?;

    vm.active_tab = Tab::Controls;
    vm.control_sub = 0;
    vm.sys = SystemStats {
        cpu_pct: 24,
        ram_pct: 52,
        ram_used_gb: 8.4,
        ram_total_gb: 16.0,
    };
    vm.ping_status = PingStatus::Ok(14);
    let (ew, eh, er) = vm.expanded_size();
    vm.cur_w = ew;
    vm.cur_h = eh;
    vm.cur_r = er;
    save_shot(&mut renderer, &mut vm, &mut hits, "06b-expanded-controls-system.png", true)?;

    vm.active_tab = Tab::Settings;
    let (ew, eh, er) = vm.expanded_size();
    vm.cur_w = ew;
    vm.cur_h = eh;
    vm.cur_r = er;
    vm.update_status = UpdateStatus::Available(UpdateCheckResult {
        current_version: "0.2.0".into(),
        latest_version: "0.3.0".into(),
        update_available: true,
        release_url: "https://github.com/fibzzyy/luna-land/releases/tag/v0.3.0".into(),
        asset_url: Some("https://github.com/fibzzyy/luna-land/releases/download/v0.3.0/Luna-Land-x64.exe".into()),
        asset_name: Some("Luna-Land-x64.exe".into()),
        asset_size: 3_400_000,
        notes: "144 Hz Apple Dynamic Island".into(),
        repo: "fibzzyy/luna-land".into(),
    });
    save_shot(&mut renderer, &mut vm, &mut hits, "06-expanded-settings-update.png", true)?;

    vm.expanded = false;
    vm.tour_step = Some(0);
    let (ow, oh, or) = vm.overlay_size();
    vm.cur_w = ow;
    vm.cur_h = oh;
    vm.cur_r = or;
    save_shot(&mut renderer, &mut vm, &mut hits, "06c-tour-welcome.png", true)?;

    vm.tour_step = Some(2);
    let (ow, oh, or) = vm.overlay_size();
    vm.cur_w = ow;
    vm.cur_h = oh;
    vm.cur_r = or;
    save_shot(&mut renderer, &mut vm, &mut hits, "06d-tour-step.png", true)?;

    vm.tour_step = None;
    vm.update_banner = Some(crate::island_ui::UpdateBannerState {
        version: "0.4.0".into(),
        current_version: "0.3.1".into(),
        notes: "Fix Jam Idle · Lirik Sinkron v2 + Terjemahan · Pengingat Update".into(),
        downloading: None,
        can_install: true,
    });
    let (ow, oh, or) = vm.overlay_size();
    vm.cur_w = ow;
    vm.cur_h = oh;
    vm.cur_r = or;
    save_shot(&mut renderer, &mut vm, &mut hits, "06e-update-banner.png", true)?;

    vm.update_banner = None;
    vm.expanded = true;
    vm.active_tab = Tab::Notifications;
    vm.notifications = vec![
        crate::island_ui::NotificationEntry {
            badge: "UP".into(),
            sender: "Update v0.4.0 Tersedia".into(),
            body: "Fix Jam Idle, Lirik Sinkron v2 + Terjemahan, & Pengingat Update.".into(),
            time: "11:45".into(),
            kind: "update".into(),
            copy_text: "Update v0.4.0 Tersedia".into(),
        },
        crate::island_ui::NotificationEntry {
            badge: "HP".into(),
            sender: "Transfer HP".into(),
            body: "Proposal-Final.pdf (1.8 MB) diterima dari iPhone.".into(),
            time: "16:24".into(),
            kind: "transfer".into(),
            copy_text: "Proposal-Final.pdf".into(),
        },
        crate::island_ui::NotificationEntry {
            badge: "AI".into(),
            sender: "AI Agent".into(),
            body: "app-release.apk siap dikirim ke HP di Transfer HP.".into(),
            time: "16:30".into(),
            kind: "agent".into(),
            copy_text: "app-release.apk".into(),
        },
    ];
    let (ew, eh, er) = vm.expanded_size();
    vm.cur_w = ew;
    vm.cur_h = eh;
    vm.cur_r = er;
    save_shot(&mut renderer, &mut vm, &mut hits, "06g-notifications-tab.png", true)?;

    // v0.4.0 visual QA shots: Idle Clock + Date, Translated Lyric Pill, Expanded Music v0.4.0
    vm.expanded = false;
    vm.media.available = false;
    vm.media.playing = false;
    vm.timer_running = false;
    vm.pairing_key = None;
    vm.mic_muted = None;
    vm.privacy = Default::default();
    vm.config.show_sys_pill = false;
    vm.downloads.clear();
    vm.config.clock_show_date = true;
    vm.clock_text = "Min 27 · 11:45".into();
    let (cw, ch) = vm.compact_base_size();
    vm.cur_w = cw;
    vm.cur_h = ch;
    vm.cur_r = ch * 0.5;
    save_shot(&mut renderer, &mut vm, &mut hits, "15-idle-clock-date.png", true)?;

    vm.config.clock_show_date = false;
    vm.config.lyrics_translate = true;
    vm.media.available = true;
    vm.media.playing = true;
    vm.media.title = "Nights".into();
    vm.media.artist = "Frank Ocean".into();
    vm.media.duration = 307.0;
    vm.media.position = 91.2;
    vm.lyrics = vec![
        crate::state::LyricLine { seconds: 86.0, text: "New beginnings, ahh".into(), words: Vec::new() },
        crate::state::LyricLine { seconds: 90.0, text: "Round your city, round the clock".into(), words: Vec::new() },
        crate::state::LyricLine { seconds: 95.0, text: "Everybody needs you".into(), words: Vec::new() },
    ];
    vm.lyric_translations = vec![
        "Awal yang baru, ahh".into(),
        "Keliling kotamu, sepanjang waktu".into(),
        "Semua orang membutuhkanmu".into(),
    ];
    vm.lyric_candidates = vec![
        crate::updater::LyricCandidate {
            source: "LRCLIB".into(),
            track_name: "Nights".into(),
            artist_name: "Frank Ocean".into(),
            album_name: "Blonde".into(),
            duration: 307.0,
            lrc: String::new(),
            score: 0.0,
        },
        crate::updater::LyricCandidate {
            source: "LRCLIB".into(),
            track_name: "Nights (Single)".into(),
            artist_name: "Frank Ocean".into(),
            album_name: "Blonde".into(),
            duration: 306.0,
            lrc: String::new(),
            score: 1.2,
        },
        crate::updater::LyricCandidate {
            source: "NetEase".into(),
            track_name: "Nights (Alt)".into(),
            artist_name: "Frank Ocean".into(),
            album_name: "Blonde".into(),
            duration: 308.0,
            lrc: String::new(),
            score: 2.0,
        },
    ];
    vm.lyric_candidate_idx = 0;
    vm.lyric_pill_w = 310.0;
    vm.lyric_scroll = 0.0;
    let (cw, ch) = vm.compact_base_size();
    vm.cur_w = cw;
    vm.cur_h = ch;
    vm.cur_r = ch * 0.5;
    save_shot(&mut renderer, &mut vm, &mut hits, "16-lyric-translated-pill.png", true)?;

    vm.expanded = true;
    vm.active_tab = Tab::Music;
    vm.lyric_offset = -0.4;
    let (ew, eh, er) = vm.expanded_size();
    vm.cur_w = ew;
    vm.cur_h = eh;
    vm.cur_r = er;
    save_shot(&mut renderer, &mut vm, &mut hits, "17-expanded-music-v040.png", true)?;
    vm.config.lyrics_translate = false;
    vm.lyric_translations.clear();
    vm.lyric_candidates.clear();
    vm.lyric_offset = 0.0;

    // v0.3.0 previews: Audio Device HUD, Voice Type Recording Pill, Audio Switcher tab, Voice Type tab
    vm.expanded = false;
    vm.hud = Some(HudKind::AudioDevice {
        name: "AirPods Pro".into(),
        battery_pct: Some(86),
        is_bluetooth: true,
    });
    let (cw, ch) = vm.compact_base_size();
    vm.cur_w = cw;
    vm.cur_h = ch;
    vm.cur_r = ch * 0.5;
    save_shot(&mut renderer, &mut vm, &mut hits, "11-audio-device-hud.png", true)?;

    vm.hud = None;
    vm.voice_state = crate::island_ui::VoiceUiState::Recording {
        elapsed_sec: 4.0,
        level: 0.72,
    };
    vm.eq_phase = 2.4;
    let (cw, ch) = vm.compact_base_size();
    vm.cur_w = cw;
    vm.cur_h = ch;
    vm.cur_r = ch * 0.5;
    save_shot(&mut renderer, &mut vm, &mut hits, "12-voice-recording-pill.png", true)?;

    vm.voice_state = crate::island_ui::VoiceUiState::Idle;
    vm.expanded = true;
    vm.active_tab = Tab::Controls;
    vm.control_sub = 1;
    vm.audio_outputs = vec![
        crate::win_audio::AudioOutputDevice {
            id: "bt-1".into(),
            name: "AirPods Pro".into(),
            is_default: true,
            is_bluetooth: true,
            battery_pct: Some(86),
        },
        crate::win_audio::AudioOutputDevice {
            id: "spk-1".into(),
            name: "Realtek High Definition Audio".into(),
            is_default: false,
            is_bluetooth: false,
            battery_pct: None,
        },
        crate::win_audio::AudioOutputDevice {
            id: "mon-1".into(),
            name: "LG UltraGear HDMI".into(),
            is_default: false,
            is_bluetooth: false,
            battery_pct: None,
        },
    ];
    let (ew, eh, er) = vm.expanded_size();
    vm.cur_w = ew;
    vm.cur_h = eh;
    vm.cur_r = er;
    save_shot(&mut renderer, &mut vm, &mut hits, "13-controls-audio-switcher.png", true)?;

    vm.control_sub = 2;
    vm.voice_ai_ready = true;
    vm.voice_history = vec![
        "Halo semuanya, ini fitur ketik suara lokal di Luna Land v0.3.0.".into(),
        "Press Alt+Shift+Space to dictate directly into any Windows app.".into(),
    ];
    save_shot(&mut renderer, &mut vm, &mut hits, "14-controls-voice-type.png", true)?;

    // v0.5.0 visual QA & promo shots on pure #FFFFFF white background
    vm.expanded = true;
    vm.active_tab = Tab::Music;
    vm.content_alpha = 1.0;
    vm.media.available = true;
    vm.media.playing = true;
    vm.media.title = "Nights".into();
    vm.media.artist = "Frank Ocean".into();
    vm.media.duration = 307.0;
    vm.media.position = 98.0;
    let (ew, eh, er) = vm.expanded_size();
    vm.cur_w = ew;
    vm.cur_h = eh;
    vm.cur_r = er;
    for (theme, fname, phase) in [
        ("obsidian", "18-theme-obsidian.png", 1.4),
        ("ambient", "19-theme-ambient-emerald.png", 1.8),
        ("midnight", "20-theme-midnight.png", 1.2),
        ("aurora", "21-theme-aurora.png", 1.6),
    ] {
        vm.config.glass_theme = theme.into();
        vm.eq_phase = phase;
        renderer.invalidate_expanded();
        save_shot(&mut renderer, &mut vm, &mut hits, fname, false)?;
    }

    // Compact pill in Ambient on pure white
    vm.expanded = false;
    vm.config.glass_theme = "ambient".into();
    vm.eq_phase = 1.8;
    vm.lyric_pill_w = renderer.measure_lyric_pill_w("Everybody needs you right here now", 2.0);
    let (cw_g, ch_g) = vm.compact_base_size();
    vm.cur_w = cw_g;
    vm.cur_h = ch_g;
    vm.cur_r = ch_g * 0.5;
    renderer.invalidate_compact();
    save_shot(&mut renderer, &mut vm, &mut hits, "22-theme-ambient-pill.png", true)?;

    // Flush Notch (both compact and expanded) in Ambient on pure white
    vm.config.notch_mode = true;
    vm.cur_y = 0.0;
    vm.config.glass_theme = "ambient".into();
    vm.expanded = false;
    let (cw_n, ch_n) = vm.compact_base_size();
    vm.cur_w = cw_n;
    vm.cur_h = ch_n;
    vm.cur_r = ch_n * 0.5;
    renderer.invalidate_compact();
    save_shot(&mut renderer, &mut vm, &mut hits, "23-flush-notch-compact.png", true)?;

    vm.expanded = true;
    let (ew_n, eh_n, er_n) = vm.expanded_size();
    vm.cur_w = ew_n;
    vm.cur_h = eh_n;
    vm.cur_r = er_n;
    renderer.invalidate_expanded();
    save_shot(&mut renderer, &mut vm, &mut hits, "24-flush-notch-expanded.png", true)?;
    vm.config.notch_mode = false;
    vm.cur_y = 4.0;

    // v0.5.0 Ambient crimson album + interactive scrubber knob preview
    let mut red_cover = vec![0u8; (96 * 96 * 4) as usize];
    for py in 0..96u32 {
        for px in 0..96u32 {
            let i = ((py * 96 + px) * 4) as usize;
            let t = py as f32 / 95.0;
            red_cover[i] = (232.0 - 52.0 * t) as u8;
            red_cover[i + 1] = (46.0 + 36.0 * t) as u8;
            red_cover[i + 2] = (54.0 + 28.0 * t) as u8;
            red_cover[i + 3] = 255;
        }
    }
    vm.album_rgba = Some((96, 96, red_cover));
    vm.media.title = "Die For You".into();
    vm.media.artist = "The Weeknd".into();
    vm.media.duration = 260.0;
    vm.media.position = 151.0;
    vm.scrub_preview_ratio = Some(0.58);
    vm.sync_album_accent_target(true);
    vm.config.glass_theme = "ambient".into();
    vm.active_tab = Tab::Music;
    let (ew, eh, er) = vm.expanded_size();
    vm.cur_w = ew;
    vm.cur_h = eh;
    vm.cur_r = er;
    renderer.invalidate_expanded();
    save_shot(&mut renderer, &mut vm, &mut hits, "25-music-scrubber-ambient-crimson.png", true)?;
    vm.scrub_preview_ratio = None;

    // v0.5.0 Ambient sapphire album
    let mut blue_cover = vec![0u8; (96 * 96 * 4) as usize];
    for py in 0..96u32 {
        for px in 0..96u32 {
            let i = ((py * 96 + px) * 4) as usize;
            let t = py as f32 / 95.0;
            blue_cover[i] = (32.0 + 34.0 * t) as u8;
            blue_cover[i + 1] = (108.0 + 48.0 * t) as u8;
            blue_cover[i + 2] = (238.0 - 24.0 * t) as u8;
            blue_cover[i + 3] = 255;
        }
    }
    vm.album_rgba = Some((96, 96, blue_cover));
    vm.media.title = "Midnight City".into();
    vm.media.artist = "M83".into();
    vm.sync_album_accent_target(true);
    renderer.invalidate_expanded();
    save_shot(&mut renderer, &mut vm, &mut hits, "26-music-ambient-sapphire.png", true)?;

    // v0.5.0 Tab AI (BYOK setup + multi-turn chatbot) in Indonesian
    vm.config.language = "id".into();
    vm.config.glass_theme = "ambient".into();
    vm.active_tab = Tab::Ai;
    let (ew, eh, er) = vm.expanded_size();
    vm.cur_w = ew;
    vm.cur_h = eh;
    vm.cur_r = er;
    vm.config.ai_provider = "gemini".into();
    vm.config.ai_api_key.clear();
    vm.ai_messages.clear();
    renderer.invalidate_expanded();
    save_shot(&mut renderer, &mut vm, &mut hits, "27-ai-byok-setup.png", true)?;

    vm.config.ai_api_key = "AIzaSyDemoKeyMaskingSafe9xQ".into();
    vm.ai_messages = vec![
        (true, "Bedanya RAM sama ROM dalam 1 kalimat?".into()),
        (false, "RAM adalah memori sementara yang cepat untuk menjalankan aplikasi aktif, sedangkan ROM adalah memori permanen tempat data sistem tersimpan meski perangkat dimatikan.".into()),
        (true, "Kasih contohnya dong".into()),
        (false, "Contoh RAM: 16 GB DDR5 di laptop untuk buka Chrome dan game. Contoh ROM: chip BIOS/UEFI yang menyalakan Windows saat booting.".into()),
    ];
    vm.ai_scroll = 0.0;
    renderer.invalidate_expanded();
    save_shot(&mut renderer, &mut vm, &mut hits, "28-ai-chatbot-multiturn.png", true)?;

    // v0.5.0 Controls -> File (8 Convert & Compress tools with vector arrows)
    vm.active_tab = Tab::Controls;
    vm.control_sub = 5;
    vm.convert_quality = 70;
    vm.convert_status = "LAPRAKIDK9.docx · 136.5 KB".into();
    vm.convert_out_dir = Some(std::path::PathBuf::from("."));
    let (ew, eh, er) = vm.expanded_size();
    vm.cur_w = ew;
    vm.cur_h = eh;
    vm.cur_r = er;
    renderer.invalidate_expanded();
    save_shot(&mut renderer, &mut vm, &mut hits, "29-controls-file-convert.png", true)?;

    // v0.5.0 Controls -> Clipboard 200
    vm.control_sub = 3;
    vm.clips = vec![
        "https://github.com/fibzzyy/luna-land".into(),
        "Kode OTP kamu: 849201 (berlaku 5 menit)".into(),
        "Alt+Shift+A untuk buka AI Chatbot di Dynamic Island".into(),
    ];
    renderer.invalidate_expanded();
    save_shot(&mut renderer, &mut vm, &mut hits, "30-controls-clipboard-200.png", true)?;

    crate::app_win::render_app_previews(out_dir)?;

    Ok(())
}
