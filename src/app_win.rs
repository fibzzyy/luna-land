use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

use qrcode::QrCode;
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

use crate::shared::{
    Note, Shared, add_local_file, materialize_named_file, persist_library, persist_notes,
    remove_stored_file,
};
use crate::state::{UiConfig, format_bytes};
use crate::updater::{
    APP_VERSION, UpdateCheckResult, check_latest_release, download_and_install_update,
};
use crate::win_system::{
    MemoryMetrics, clipboard_get_text, clipboard_set_files, clipboard_set_text, memory_metrics,
    pick_open_files, pick_save_file, set_autostart_enabled, shell_open, start_file_drag_out,
    trim_working_set,
};
use crate::win_wifidirect::DirectApInfo;

static GEIST_REG: &[u8] = include_bytes!("assets/Geist-Regular.ttf");
static GEIST_BOLD: &[u8] = include_bytes!("assets/Geist-SemiBold.ttf");
static LUNARE_MARK_BLACK: &[u8] = include_bytes!("assets/lunare-mark-black.png");

const APP_W: f32 = 880.0;
const APP_H: f32 = 668.0;
const SIDEBAR_W: f32 = 216.0;

const C_SIDEBAR: (u8, u8, u8, u8) = (238, 238, 233, 255);
const C_SIDEBAR_HOV: (u8, u8, u8, u8) = (229, 229, 223, 255);
const C_BG: (u8, u8, u8, u8) = (246, 246, 243, 255);
const C_CARD: (u8, u8, u8, u8) = (255, 255, 255, 255);
const C_SUBTLE: (u8, u8, u8, u8) = (244, 244, 240, 255);
const C_TROUGH: (u8, u8, u8, u8) = (233, 233, 227, 255);
const C_ROW_HOV: (u8, u8, u8, u8) = (249, 249, 246, 255);
const C_INK: (u8, u8, u8, u8) = (20, 20, 19, 255);
const C_INK_HOV: (u8, u8, u8, u8) = (44, 44, 42, 255);
const C_MUTED: (u8, u8, u8, u8) = (96, 96, 91, 255);
const C_FAINT: (u8, u8, u8, u8) = (146, 146, 140, 255);
const C_BORDER: (u8, u8, u8, u8) = (226, 226, 219, 255);
const C_BORDER_HI: (u8, u8, u8, u8) = (206, 206, 198, 255);
const C_DIVIDER: (u8, u8, u8, u8) = (238, 238, 232, 255);
const C_CODE_BG: (u8, u8, u8, u8) = (24, 24, 24, 255);
const C_CODE_FG: (u8, u8, u8, u8) = (242, 242, 238, 255);
const C_CODE_DIM: (u8, u8, u8, u8) = (158, 158, 152, 255);
const C_DANGER: (u8, u8, u8, u8) = (180, 35, 24, 255);
const C_DANGER_BG: (u8, u8, u8, u8) = (253, 242, 241, 255);

#[derive(Clone, Copy, PartialEq, Eq)]
enum NavTab {
    Island,
    Transfer,
    Agent,
    Update,
}

#[derive(Clone)]
enum AppAction {
    Nav(NavTab),
    SetLang(bool),
    OpenGuide,
    GuideStep(u8),
    FinishGuide,
    SetShape(bool),
    SetGlassTheme(&'static str),
    ToggleIslandPreview,
    ToggleAutoLyrics,
    ToggleLyricsTranslate,
    ToggleLyricKaraoke,
    ToggleClockIdle,
    ToggleClockDate,
    ToggleDownloadsPill,
    ToggleMirrorPcNotifs,
    ToggleAutoPeek,
    ToggleHudOsd,
    ToggleFullscreenHide,
    ToggleSilent,
    SetFocusMin(i32),
    CycleMonitorMode,
    ToggleAutostart,
    CopyMcpConfig,
    StartDirectOffline,
    AllowFirewall,
    ToggleSameWifi,
    ResetQrSession,
    SetDirectQrStep(u8),
    CycleIp,
    CopyLinkOrPass,
    SetTransferPane(u8),
    PickFiles,
    OpenFile(String, String),
    CopyFile(String, String),
    ShareFile(String),
    SaveFile(String, String),
    DeleteFile(String),
    FocusNoteInput,
    SendNote,
    DeleteNote(String),
    ClearNotes,
    CopyText(String),
    CheckUpdate,
    InstallUpdate,
    OpenReleaseUrl,
    OpenGithubUrl,
    OpenGithubIssuesUrl,
    OpenSupportUrl,
    OpenPictures,
    ImportJson,
    ExportJson,
    QuitAll,
}

#[derive(Clone)]
struct Hit {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    action: AppAction,
}

#[derive(Clone)]
enum AppUpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(UpdateCheckResult),
    Downloading(u8),
    Error(String),
}

enum BgMsg {
    Checked(Result<UpdateCheckResult, String>),
    Progress(u8),
    Finished(Result<String, String>),
    DirectApReady(Result<DirectApInfo, String>),
}

#[derive(Hash, PartialEq, Eq, Clone, Copy)]
struct GKey {
    bold: bool,
    px_x4: u16,
    ch: char,
}

struct CGlyph {
    metrics: fontdue::Metrics,
    bitmap: Vec<u8>,
}

struct AppRenderer {
    font_reg: fontdue::Font,
    font_bold: fontdue::Font,
    glyphs: HashMap<GKey, CGlyph>,
    mark_rgba: (u32, u32, Vec<u8>),
    pixmap: Option<Pixmap>,
}

struct AppVm {
    tab: NavTab,
    config: UiConfig,
    autostart: bool,
    memory: MemoryMetrics,
    hover: Option<(f32, f32)>,
    toast: Option<String>,
    update_state: AppUpdateState,
    latest_release: Option<UpdateCheckResult>,
    pairing_key: Option<String>,
    phone_port: u16,
    addresses: Vec<String>,
    selected_ip: Option<String>,
    direct_ap: Option<DirectApInfo>,
    direct_starting: bool,
    direct_qr_step: u8,
    fw_public_ok: bool,
    qr_side: usize,
    qr_cells: Vec<bool>,
    transfer_pane: u8,
    files: Vec<(String, String, u64, bool, bool)>,
    notes: Vec<(String, bool, String)>,
    note_draft: String,
    note_focused: bool,
    scroll_y: f32,
    guide_step: Option<u8>,
}

impl AppRenderer {
    fn new() -> Self {
        let settings = fontdue::FontSettings { scale: 64.0, ..Default::default() };
        let font_reg = fontdue::Font::from_bytes(GEIST_REG, settings).expect("Geist Regular");
        let font_bold = fontdue::Font::from_bytes(GEIST_BOLD, settings).expect("Geist SemiBold");
        let mark_img = image::load_from_memory(LUNARE_MARK_BLACK)
            .expect("Lunare mark")
            .to_rgba8();
        let mark_rgba = (mark_img.width(), mark_img.height(), mark_img.into_raw());
        Self {
            font_reg,
            font_bold,
            glyphs: HashMap::with_capacity(240),
            mark_rgba,
            pixmap: None,
        }
    }

    fn render(&mut self, vm: &AppVm, w_log: f32, h_log: f32, s: f32, hits: &mut Vec<Hit>) -> &Pixmap {
        hits.clear();
        let px_w = ((w_log * s).round() as u32).max(16);
        let px_h = ((h_log * s).round() as u32).max(16);
        let need_alloc = match &self.pixmap {
            Some(p) => p.width() != px_w || p.height() != px_h,
            None => true,
        };
        if need_alloc {
            self.pixmap = Pixmap::new(px_w, px_h);
        }
        let mut pm = self.pixmap.take().unwrap();
        pm.fill(Color::from_rgba8(C_BG.0, C_BG.1, C_BG.2, 255));

        self.fill_rect(&mut pm, s, 0.0, 0.0, SIDEBAR_W, h_log, C_SIDEBAR);
        self.fill_rect(&mut pm, s, SIDEBAR_W, 0.0, 1.0, h_log, C_BORDER);
        self.draw_sidebar(&mut pm, s, vm, h_log, hits);

        let cx = SIDEBAR_W + 30.0;
        let cy = 24.0;
        let cw = w_log - SIDEBAR_W - 60.0;
        let ch = h_log - 48.0;

        if let Some(step) = vm.guide_step {
            self.draw_guide_view(&mut pm, s, vm, step, cx, cy, cw, ch, hits);
        } else {
            match vm.tab {
                NavTab::Island => self.draw_island_view(&mut pm, s, vm, cx, cy, cw, ch, hits),
                NavTab::Transfer => self.draw_transfer_view(&mut pm, s, vm, cx, cy, cw, ch, hits),
                NavTab::Agent => self.draw_agent_view(&mut pm, s, vm, cx, cy, cw, ch, hits),
                NavTab::Update => self.draw_update_view(&mut pm, s, vm, cx, cy, cw, ch, hits),
            }
        }

        if let Some(msg) = &vm.toast {
            let tw = (self.measure_text(msg, 12.0, true, s) + 34.0).clamp(150.0, 420.0);
            let tx = w_log - 28.0 - tw;
            let ty = h_log - 46.0;
            self.fill_rounded(&mut pm, s, tx, ty, tw, 32.0, 16.0, C_INK);
            self.draw_text(&mut pm, s, msg, tx + 14.0, ty + 16.0, tw - 28.0, 12.0, true, C_CARD, Align::Center);
        }

        self.pixmap = Some(pm);
        self.pixmap.as_ref().unwrap()
    }

    fn draw_sidebar(&mut self, pm: &mut Pixmap, s: f32, vm: &AppVm, h_log: f32, hits: &mut Vec<Hit>) {
        let en = vm.config.is_en();

        let mark_buf = self.mark_rgba.2.clone();
        self.blit_rgba(pm, s, &mark_buf, self.mark_rgba.0, self.mark_rgba.1, 16.0, 20.0, 28.0, 28.0);
        self.draw_text(pm, s, "Luna Land", 52.0, 30.0, 140.0, 14.8, true, C_INK, Align::Left);
        self.draw_text(pm, s, &format!("v{APP_VERSION}"), 52.0, 44.5, 100.0, 10.6, false, C_FAINT, Align::Left);

        let items: [(u8, &str, bool, AppAction); 5] = [
            (0, "Dynamic Island", vm.guide_step.is_none() && vm.tab == NavTab::Island, AppAction::Nav(NavTab::Island)),
            (1, if en { "Phone Transfer" } else { "Transfer HP" }, vm.guide_step.is_none() && vm.tab == NavTab::Transfer, AppAction::Nav(NavTab::Transfer)),
            (2, "AI Agent", vm.guide_step.is_none() && vm.tab == NavTab::Agent, AppAction::Nav(NavTab::Agent)),
            (3, if en { "Updates" } else { "Pembaruan" }, vm.guide_step.is_none() && vm.tab == NavTab::Update, AppAction::Nav(NavTab::Update)),
            (4, if en { "Guide" } else { "Panduan" }, vm.guide_step.is_some(), AppAction::OpenGuide),
        ];

        let mut ny = 68.0;
        let ix = 12.0;
        let iw = SIDEBAR_W - 24.0;
        let ih = 36.0;
        for (icon_id, label, active, action) in items {
            let hov = in_rect(vm.hover, ix, ny, iw, ih);
            if active {
                self.fill_rounded(pm, s, ix, ny, iw, ih, 9.0, C_CARD);
                self.stroke_rounded(pm, s, ix, ny, iw, ih, 9.0, 1.0, C_BORDER);
            } else if hov {
                self.fill_rounded(pm, s, ix, ny, iw, ih, 9.0, C_SIDEBAR_HOV);
            }

            let fg = if active || hov { C_INK } else { C_MUTED };
            self.draw_nav_icon(pm, s, icon_id, ix + 13.0, ny + ih * 0.5, fg);
            self.draw_text(pm, s, label, ix + 37.0, ny + ih * 0.5, iw - 62.0, 12.8, active, fg, Align::Left);
            if icon_id == 3 && matches!(vm.update_state, AppUpdateState::Available(_)) {
                self.fill_circle(pm, s, ix + iw - 14.0, ny + ih * 0.5, 4.0, (10, 132, 255, 255));
            }
            hits.push(Hit { x: ix, y: ny, w: iw, h: ih, action });
            ny += ih + 4.0;
        }

        // Prominent GitHub Star + Trakteer Support cards in Desktop App sidebar
        let gh_y = h_log - 186.0;
        let gh_h = 36.0;
        let gh_hov = in_rect(vm.hover, ix, gh_y, iw, gh_h);
        self.fill_rounded(
            pm,
            s,
            ix,
            gh_y,
            iw,
            gh_h,
            10.0,
            if gh_hov { (36, 36, 40, 255) } else { (24, 24, 28, 255) },
        );
        self.draw_text(
            pm,
            s,
            if en { "★ Star on GitHub" } else { "★ Star di GitHub" },
            ix,
            gh_y + gh_h * 0.5,
            iw,
            12.4,
            true,
            (255, 224, 102, 255),
            Align::Center,
        );
        hits.push(Hit { x: ix, y: gh_y, w: iw, h: gh_h, action: AppAction::OpenGithubUrl });

        let sup_y = h_log - 142.0;
        let sup_h = 36.0;
        let sup_hov = in_rect(vm.hover, ix, sup_y, iw, sup_h);
        self.fill_rounded(
            pm,
            s,
            ix,
            sup_y,
            iw,
            sup_h,
            10.0,
            if sup_hov { (255, 114, 58, 255) } else { (238, 92, 42, 255) },
        );
        self.draw_text(
            pm,
            s,
            if en { "♥ Support / Tip" } else { "♥ Trakteer Kopi" },
            ix,
            sup_y + sup_h * 0.5,
            iw,
            12.4,
            true,
            (255, 255, 255, 255),
            Align::Center,
        );
        hits.push(Hit { x: ix, y: sup_y, w: iw, h: sup_h, action: AppAction::OpenSupportUrl });

        let lang_y = h_log - 96.0;
        self.draw_segmented(
            pm,
            s,
            vm,
            ix,
            lang_y,
            iw,
            30.0,
            &[("ID", !en, AppAction::SetLang(false)), ("EN", en, AppAction::SetLang(true))],
            hits,
        );

        let cta_y = h_log - 56.0;
        self.draw_primary_btn(
            pm,
            s,
            vm,
            ix,
            cta_y,
            iw,
            36.0,
            9.5,
            if en { "Open Island" } else { "Buka Island" },
            AppAction::ToggleIslandPreview,
            hits,
        );
    }

    fn draw_nav_icon(&self, pm: &mut Pixmap, s: f32, id: u8, cx: f32, cy: f32, col: (u8, u8, u8, u8)) {
        match id {
            0 => {
                self.stroke_rounded(pm, s, cx - 7.5, cy - 4.0, 15.0, 8.0, 4.0, 1.45, col);
                self.fill_circle(pm, s, cx + 3.2, cy, 1.35, col);
            }
            1 => {
                self.stroke_polyline(pm, s, &[(cx - 6.0, cy - 3.0), (cx + 6.0, cy - 3.0)], 1.4, col);
                self.stroke_polyline(pm, s, &[(cx + 3.0, cy - 5.8), (cx + 6.0, cy - 3.0), (cx + 3.0, cy - 0.2)], 1.4, col);
                self.stroke_polyline(pm, s, &[(cx + 6.0, cy + 3.0), (cx - 6.0, cy + 3.0)], 1.4, col);
                self.stroke_polyline(pm, s, &[(cx - 3.0, cy + 0.2), (cx - 6.0, cy + 3.0), (cx - 3.0, cy + 5.8)], 1.4, col);
            }
            2 => {
                self.stroke_rounded(pm, s, cx - 7.0, cy - 5.5, 14.0, 11.0, 3.0, 1.35, col);
                self.stroke_polyline(pm, s, &[(cx - 3.8, cy - 2.0), (cx - 1.0, cy + 0.2), (cx - 3.8, cy + 2.4)], 1.35, col);
                self.stroke_polyline(pm, s, &[(cx + 0.8, cy + 2.4), (cx + 4.2, cy + 2.4)], 1.35, col);
            }
            3 => {
                self.stroke_polyline(pm, s, &[(cx, cy - 5.8), (cx, cy + 2.5)], 1.4, col);
                self.stroke_polyline(pm, s, &[(cx - 3.2, cy - 0.5), (cx, cy + 2.7), (cx + 3.2, cy - 0.5)], 1.4, col);
                self.stroke_polyline(pm, s, &[(cx - 6.0, cy + 2.5), (cx - 6.0, cy + 5.5), (cx + 6.0, cy + 5.5), (cx + 6.0, cy + 2.5)], 1.4, col);
            }
            4 => {
                self.stroke_rounded(pm, s, cx - 5.5, cy - 6.5, 11.0, 13.0, 2.5, 1.35, col);
                self.stroke_polyline(pm, s, &[(cx - 2.5, cy - 2.2), (cx + 2.5, cy - 2.2)], 1.3, col);
                self.stroke_polyline(pm, s, &[(cx - 2.5, cy + 1.2), (cx + 2.5, cy + 1.2)], 1.3, col);
            }
            _ => {
                self.stroke_rounded(pm, s, cx - 5.2, cy - 3.5, 9.2, 8.2, 2.4, 1.35, col);
                self.stroke_polyline(pm, s, &[(cx + 4.0, cy - 1.5), (cx + 6.4, cy - 1.5), (cx + 6.4, cy + 2.0), (cx + 4.0, cy + 2.0)], 1.3, col);
                self.stroke_polyline(pm, s, &[(cx - 4.5, cy + 6.0), (cx + 3.8, cy + 6.0)], 1.3, col);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_island_view(&mut self, pm: &mut Pixmap, s: f32, vm: &AppVm, x: f32, y: f32, w: f32, _h: f32, hits: &mut Vec<Hit>) {
        let en = vm.config.is_en();
        self.draw_text(pm, s, "Dynamic Island", x, y + 12.0, 260.0, 19.5, true, C_INK, Align::Left);

        if let AppUpdateState::Available(ref r) = vm.update_state {
            let lbl = if en {
                format!("Update v{} Available", r.latest_version)
            } else {
                format!("Update v{} Tersedia", r.latest_version)
            };
            let bw = 166.0;
            self.draw_primary_btn(
                pm,
                s,
                vm,
                x + w - bw,
                y - 2.0,
                bw,
                28.0,
                14.0,
                &lbl,
                AppAction::Nav(NavTab::Update),
                hits,
            );
        }

        let sy = y + 30.0;
        let sh = 88.0;
        let gap = 14.0;
        let cw = (w - gap) * 0.5;

        for (i, (is_notch, title, sub)) in [
            (false, "Dynamic Pill", if en { "Floating matte capsule" } else { "Kapsul melayang di tengah" }),
            (true, "Flush Notch", if en { "Docked flush to screen edge" } else { "Menempel rata di tepi atas" }),
        ]
        .into_iter()
        .enumerate()
        {
            let sx = x + i as f32 * (cw + gap);
            let selected = vm.config.notch_mode == is_notch;
            let hov = in_rect(vm.hover, sx, sy, cw, sh);
            self.fill_rounded(pm, s, sx, sy, cw, sh, 12.0, if hov && !selected { C_ROW_HOV } else { C_CARD });
            self.stroke_rounded(
                pm,
                s,
                sx,
                sy,
                cw,
                sh,
                12.0,
                if selected { 1.8 } else { 1.0 },
                if selected { C_INK } else { C_BORDER },
            );

            let mx = sx + 14.0;
            let my = sy + 10.0;
            let mw = cw - 28.0;
            let mh = 40.0;
            self.fill_rounded(pm, s, mx, my, mw, mh, 8.0, (242, 242, 237, 255));
            self.stroke_rounded(pm, s, mx, my, mw, mh, 8.0, 1.0, (230, 230, 224, 255));
            self.fill_circle(pm, s, mx + 12.0, my + 9.0, 2.2, (206, 206, 200, 255));
            self.fill_circle(pm, s, mx + 20.0, my + 9.0, 2.2, (206, 206, 200, 255));
            self.fill_rounded(pm, s, mx + mw - 30.0, my + 7.0, 20.0, 4.0, 2.0, (206, 206, 200, 255));

            let pill_w = 88.0;
            let px = mx + (mw - pill_w) * 0.5;
            if is_notch {
                self.fill_rounded(pm, s, px, my, pill_w, 19.0, 7.0, C_INK);
                self.fill_rect(pm, s, px, my, pill_w, 8.0, C_INK);
                self.fill_circle(pm, s, px + pill_w - 13.0, my + 9.5, 2.5, (64, 68, 78, 255));
            } else {
                self.fill_rounded(pm, s, px, my + 6.0, pill_w, 18.0, 9.0, C_INK);
                self.fill_circle(pm, s, px + pill_w - 13.0, my + 15.0, 2.5, (64, 68, 78, 255));
            }

            self.draw_text(pm, s, title, sx + 14.0, sy + 58.0, cw - 52.0, 12.8, true, C_INK, Align::Left);
            self.draw_text(pm, s, sub, sx + 14.0, sy + 74.0, cw - 52.0, 11.0, false, C_MUTED, Align::Left);

            if selected {
                let bx = sx + cw - 24.0;
                let by = sy + 66.0;
                self.fill_circle(pm, s, bx, by, 9.0, C_INK);
                self.stroke_polyline(pm, s, &[(bx - 3.6, by + 0.2), (bx - 1.0, by + 2.8), (bx + 3.8, by - 2.6)], 1.6, C_CARD);
            }
            hits.push(Hit { x: sx, y: sy, w: cw, h: sh, action: AppAction::SetShape(is_notch) });
        }

        let gy = sy + sh + 8.0;
        let row_h = 30.5;
        let rows: [(&str, &str, bool, AppAction); 12] = [
            (
                if en { "Island HUD" } else { "HUD Island" },
                if en { "Volume, audio device, charger & brightness without Windows popup" } else { "Suara, perangkat audio, charger & kecerahan tanpa popup Windows" },
                vm.config.hud_osd,
                AppAction::ToggleHudOsd,
            ),
            (
                if en { "Synced Lyrics" } else { "Lirik Sinkron" },
                if en { "Multi-candidate synced lyrics with saved per-song timing offset" } else { "Lirik berjalan multi-versi dengan offset tersimpan tiap lagu" },
                vm.config.auto_lyrics,
                AppAction::ToggleAutoLyrics,
            ),
            (
                if en { "Translate Foreign Lyrics" } else { "Terjemahan Lirik Asing" },
                if en { "Show subtle translated line below synced lyrics (cached offline)" } else { "Tampilkan terjemahan halus di bawah lirik asing (ber-cache lokal)" },
                vm.config.lyrics_translate,
                AppAction::ToggleLyricsTranslate,
            ),
            (
                if en { "Karaoke Lyric Sweep" } else { "Efek Karaoke Lirik" },
                if en { "Sweep white highlight left-to-right across active line (off = crisp Apple line sync)" } else { "Sapuan warna putih kiri-ke-kanan di baris aktif (mati = sorot 1 baris bersih)" },
                vm.config.lyric_karaoke,
                AppAction::ToggleLyricKaraoke,
            ),
            (
                if en { "Show Clock When Idle" } else { "Tampilkan Jam saat Idle" },
                if en { "Show digital time when no media is playing (off = minimal clean capsule)" } else { "Tampilkan waktu digital saat tidak memutar media (mati = kapsul minimalis)" },
                vm.config.show_clock_idle,
                AppAction::ToggleClockIdle,
            ),
            (
                if en { "Show Date in Clock Pill" } else { "Tanggal di Jam Idle" },
                if en { "Display short day and date next to clock when idle" } else { "Tampilkan hari dan tanggal singkat di samping jam saat idle" },
                vm.config.clock_show_date,
                AppAction::ToggleClockDate,
            ),
            (
                if en { "Monitor Active Downloads" } else { "Pantau Unduhan di Pill" },
                if en { "Only shows live active browser downloads (ignores stale files)" } else { "Hanya tampilkan unduhan browser yang sedang aktif berjalan" },
                vm.config.show_downloads_pill,
                AppAction::ToggleDownloadsPill,
            ),
            (
                if en { "PC App Notifications" } else { "Notifikasi Aplikasi PC" },
                if en { "Mirror Discord, WhatsApp, Telegram & Windows notifications into Island" } else { "Tampilkan notif Discord, WhatsApp, Telegram & aplikasi PC di Island" },
                vm.config.mirror_pc_notifications,
                AppAction::ToggleMirrorPcNotifs,
            ),
            (
                if en { "Auto-Shrink on Maximized" } else { "Mengecil Otomatis" },
                if en { "Slim bar when maximized (or double-click Island anytime)" } else { "Jadi tipis saat jendela penuh (atau klik 2x Island)" },
                vm.config.auto_peek,
                AppAction::ToggleAutoPeek,
            ),
            (
                if en { "Hide in Fullscreen" } else { "Sembunyi saat Fullscreen" },
                if en { "Pauses at 0 FPS during fullscreen games or videos" } else { "Otomatis hilang saat game atau video layar penuh" },
                vm.config.fullscreen_auto_hide,
                AppAction::ToggleFullscreenHide,
            ),
            (
                if en { "Island Notifications" } else { "Notifikasi Island" },
                if en { "Compact alert for files, downloads, and new app updates" } else { "Banner singkat untuk file masuk, unduhan, dan pengingat update" },
                !vm.config.silent,
                AppAction::ToggleSilent,
            ),
            (
                if en { "Start with Windows" } else { "Jalankan saat Windows Nyala" },
                if en { "Launches quietly in the background on startup" } else { "Aktif otomatis di latar belakang saat Windows nyala" },
                vm.autostart,
                AppAction::ToggleAutostart,
            ),
        ];

        let gh = row_h * rows.len() as f32;
        self.fill_rounded(pm, s, x, gy, w, gh, 12.0, C_CARD);
        self.stroke_rounded(pm, s, x, gy, w, gh, 12.0, 1.0, C_BORDER);

        for (i, (title, sub, val, act)) in rows.into_iter().enumerate() {
            let ry = gy + i as f32 * row_h;
            if in_rect(vm.hover, x, ry, w, row_h) {
                self.fill_rounded(pm, s, x + 4.0, ry + 2.0, w - 8.0, row_h - 4.0, 8.0, C_ROW_HOV);
            }
            if i > 0 {
                self.fill_rect(pm, s, x + 16.0, ry, w - 32.0, 1.0, C_DIVIDER);
            }
            self.draw_text(pm, s, title, x + 16.0, ry + 11.2, w - 84.0, 12.0, true, C_INK, Align::Left);
            self.draw_text(pm, s, sub, x + 16.0, ry + 23.8, w - 84.0, 10.4, false, C_MUTED, Align::Left);
            self.draw_toggle(pm, s, x + w - 54.0, ry + 5.2, val);
            hits.push(Hit { x, y: ry, w, h: row_h, action: act });
        }

        let fy = gy + gh + 8.0;
        let fh = 117.0;
        self.fill_rounded(pm, s, x, fy, w, fh, 12.0, C_CARD);
        self.stroke_rounded(pm, s, x, fy, w, fh, 12.0, 1.0, C_BORDER);

        self.draw_text(pm, s, if en { "Island Theme" } else { "Tema Island" }, x + 16.0, fy + 13.0, 150.0, 12.2, true, C_INK, Align::Left);
        self.draw_text(pm, s, if en { "4 signature styles · 0 KB RAM" } else { "4 gaya khas · 0 KB RAM" }, x + 16.0, fy + 26.5, 162.0, 10.2, false, C_MUTED, Align::Left);
        self.draw_segmented(
            pm,
            s,
            vm,
            x + w - 316.0,
            fy + 5.5,
            300.0,
            28.0,
            &[
                ("Obsidian", vm.config.glass_theme == "obsidian", AppAction::SetGlassTheme("obsidian")),
                ("Ambient", vm.config.glass_theme == "ambient", AppAction::SetGlassTheme("ambient")),
                ("Midnight", vm.config.glass_theme == "midnight", AppAction::SetGlassTheme("midnight")),
                ("Aurora", vm.config.glass_theme == "aurora", AppAction::SetGlassTheme("aurora")),
            ],
            hits,
        );

        let f1y = fy + 39.0;
        self.fill_rect(pm, s, x + 16.0, f1y, w - 32.0, 1.0, C_DIVIDER);
        self.draw_text(pm, s, if en { "Display Monitor" } else { "Layar Tampilan" }, x + 16.0, f1y + 13.0, 260.0, 12.2, true, C_INK, Align::Left);
        self.draw_text(pm, s, if en { "Multi-monitor placement · Voice Type: Alt+Shift+Space" } else { "Posisi multi-monitor · Ketik Suara: Alt+Shift+Space" }, x + 16.0, f1y + 26.5, w - 180.0, 10.5, false, C_MUTED, Align::Left);
        let mon_lbl = match vm.config.monitor_mode.as_str() {
            "cursor" => if en { "Follow Cursor".into() } else { "Ikuti Kursor".into() },
            "primary" => if en { "Primary".into() } else { "Utama".into() },
            n => format!("Monitor {n}"),
        };
        self.draw_secondary_btn(pm, s, vm, x + w - 144.0, f1y + 5.5, 128.0, 28.0, &mon_lbl, false, AppAction::CycleMonitorMode, hits);

        let f2y = fy + 78.0;
        self.fill_rect(pm, s, x + 16.0, f2y, w - 32.0, 1.0, C_DIVIDER);
        self.draw_text(pm, s, if en { "Focus Duration" } else { "Durasi Fokus" }, x + 16.0, f2y + 13.0, 260.0, 12.2, true, C_INK, Align::Left);
        self.draw_text(pm, s, if en { "Pomodoro timer in Dynamic Island" } else { "Timer Pomodoro di Dynamic Island" }, x + 16.0, f2y + 26.5, 280.0, 10.5, false, C_MUTED, Align::Left);

        self.draw_segmented(
            pm,
            s,
            vm,
            x + w - 236.0,
            f2y + 5.5,
            220.0,
            28.0,
            &[
                ("15m", vm.config.focus_minutes == 15, AppAction::SetFocusMin(15)),
                ("25m", vm.config.focus_minutes == 25, AppAction::SetFocusMin(25)),
                ("45m", vm.config.focus_minutes == 45, AppAction::SetFocusMin(45)),
                ("50m", vm.config.focus_minutes == 50, AppAction::SetFocusMin(50)),
            ],
            hits,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_transfer_view(&mut self, pm: &mut Pixmap, s: f32, vm: &AppVm, x: f32, y: f32, w: f32, h: f32, hits: &mut Vec<Hit>) {
        let en = vm.config.is_en();
        let paired = vm.pairing_key.is_some();

        self.draw_text(pm, s, if en { "Phone Transfer" } else { "Transfer HP" }, x, y + 14.0, 240.0, 19.5, true, C_INK, Align::Left);

        let mut rx = x + w;
        if paired {
            let bw = 88.0;
            rx -= bw;
            self.draw_secondary_btn(pm, s, vm, rx, y - 1.0, bw, 32.0, if en { "Disconnect" } else { "Putuskan" }, true, AppAction::ToggleSameWifi, hits);
            rx -= 8.0;
        } else {
            let bw = 96.0;
            rx -= bw;
            self.draw_secondary_btn(pm, s, vm, rx, y - 1.0, bw, 32.0, if en { "Same Wi-Fi" } else { "Wi-Fi Sama" }, false, AppAction::ToggleSameWifi, hits);
            rx -= 8.0;
        }
        let dw = 118.0;
        rx -= dw;
        let direct_lbl = if vm.direct_starting {
            if en { "Starting…" } else { "Menyalakan…" }
        } else {
            "Direct Offline"
        };
        self.draw_primary_btn(pm, s, vm, rx, y - 1.0, dw, 32.0, 8.5, direct_lbl, AppAction::StartDirectOffline, hits);

        let by = y + 44.0;
        let bh = h - 44.0;
        let left_w = 224.0;
        let gap = 14.0;
        let right_x = x + left_w + gap;
        let right_w = w - left_w - gap;

        self.fill_rounded(pm, s, x, by, left_w, bh, 12.0, C_CARD);
        self.stroke_rounded(pm, s, x, by, left_w, bh, 12.0, 1.0, C_BORDER);

        self.fill_rounded(pm, s, right_x, by, right_w, bh, 12.0, C_CARD);
        self.stroke_rounded(pm, s, right_x, by, right_w, bh, 12.0, 1.0, C_BORDER);

        let pad = 14.0;
        let lx = x + pad;
        let lw = left_w - pad * 2.0;

        if let Some(ref ap) = vm.direct_ap {
            self.draw_segmented(
                pm,
                s,
                vm,
                lx,
                by + pad,
                lw,
                30.0,
                &[
                    ("1. Wi-Fi", vm.direct_qr_step == 0, AppAction::SetDirectQrStep(0)),
                    (if en { "2. Open" } else { "2. Buka HP" }, vm.direct_qr_step == 1, AppAction::SetDirectQrStep(1)),
                ],
                hits,
            );

            let qr_box = 172.0;
            let qx = x + (left_w - qr_box) * 0.5;
            let qy = by + 58.0;
            self.fill_rounded(pm, s, qx, qy, qr_box, qr_box, 10.0, C_CARD);
            self.stroke_rounded(pm, s, qx, qy, qr_box, qr_box, 10.0, 1.0, C_BORDER);
            self.draw_qr(pm, s, vm, qx + 10.0, qy + 10.0, qr_box - 20.0);

            let info_y = qy + qr_box + 14.0;
            self.fill_rounded(pm, s, lx, info_y, lw, 52.0, 9.0, C_SUBTLE);
            if vm.direct_qr_step == 0 {
                self.draw_text(pm, s, &ap.ssid, lx + 10.0, info_y + 18.0, lw - 20.0, 11.4, true, C_INK, Align::Left);
                self.draw_text(pm, s, &format!("Pass: {}", ap.password), lx + 10.0, info_y + 35.0, lw - 20.0, 11.2, false, C_MUTED, Align::Left);
                self.draw_primary_btn(
                    pm,
                    s,
                    vm,
                    lx,
                    info_y + 64.0,
                    lw,
                    34.0,
                    9.0,
                    if en { "Next: Open Page QR" } else { "Lanjut ke QR Halaman" },
                    AppAction::SetDirectQrStep(1),
                    hits,
                );
            } else {
                self.draw_text(pm, s, if en { "Scan to open page" } else { "Scan buka halaman" }, lx + 10.0, info_y + 18.0, lw - 20.0, 11.4, true, C_INK, Align::Left);
                let url = format!("http://{}:{}", ap.ip, vm.phone_port);
                self.draw_text(pm, s, &url, lx + 10.0, info_y + 35.0, lw - 20.0, 10.8, false, C_MUTED, Align::Left);
                self.draw_secondary_btn(
                    pm,
                    s,
                    vm,
                    lx,
                    info_y + 64.0,
                    lw,
                    34.0,
                    if en { "Copy Session Link" } else { "Salin Tautan" },
                    false,
                    AppAction::CopyLinkOrPass,
                    hits,
                );
            }
            self.draw_text(
                pm,
                s,
                if en { "Saved on phone — scan QR once" } else { "QR tersimpan — HP cukup scan sekali" },
                lx,
                by + bh - 46.0,
                lw,
                10.4,
                false,
                C_FAINT,
                Align::Center,
            );
            if !vm.fw_public_ok {
                self.draw_chip_btn(
                    pm,
                    s,
                    vm,
                    lx,
                    by + bh - 34.0,
                    lw * 0.58,
                    24.0,
                    if en { "Allow Firewall" } else { "Buka Firewall" },
                    false,
                    AppAction::AllowFirewall,
                    hits,
                );
                self.draw_chip_btn(
                    pm,
                    s,
                    vm,
                    lx + lw * 0.62,
                    by + bh - 34.0,
                    lw * 0.38,
                    24.0,
                    "Reset QR",
                    false,
                    AppAction::ResetQrSession,
                    hits,
                );
            } else {
                self.draw_chip_btn(
                    pm,
                    s,
                    vm,
                    lx + (lw - 96.0) * 0.5,
                    by + bh - 34.0,
                    96.0,
                    24.0,
                    "Reset QR",
                    false,
                    AppAction::ResetQrSession,
                    hits,
                );
            }
        } else if paired {
            self.draw_text(pm, s, if en { "Scan with phone camera" } else { "Scan dari kamera HP" }, lx, by + 26.0, lw, 12.8, true, C_INK, Align::Center);
            let qr_box = 172.0;
            let qx = x + (left_w - qr_box) * 0.5;
            let qy = by + 50.0;
            self.fill_rounded(pm, s, qx, qy, qr_box, qr_box, 10.0, C_CARD);
            self.stroke_rounded(pm, s, qx, qy, qr_box, qr_box, 10.0, 1.0, C_BORDER);
            self.draw_qr(pm, s, vm, qx + 10.0, qy + 10.0, qr_box - 20.0);

            let ip = vm.selected_ip.as_deref().unwrap_or("—");
            let info_y = qy + qr_box + 16.0;
            self.fill_rounded(pm, s, lx, info_y, lw, 38.0, 9.0, C_SUBTLE);
            self.draw_text(pm, s, &format!("{ip}:{}", vm.phone_port), lx + 8.0, info_y + 19.0, lw - 16.0, 12.0, true, C_INK, Align::Center);
            self.draw_secondary_btn(pm, s, vm, lx, info_y + 48.0, lw, 32.0, if en { "Copy Session Link" } else { "Salin Tautan" }, false, AppAction::CopyLinkOrPass, hits);
            if vm.addresses.len() >= 2 {
                self.draw_secondary_btn(pm, s, vm, lx, info_y + 86.0, lw, 30.0, if en { "Switch Network IP" } else { "Ganti Alamat IP" }, false, AppAction::CycleIp, hits);
            }
            self.draw_text(
                pm,
                s,
                if en { "Saved on phone — scan once" } else { "QR tersimpan — scan sekali" },
                lx,
                by + bh - 46.0,
                lw,
                10.4,
                false,
                C_FAINT,
                Align::Center,
            );
            if !vm.fw_public_ok {
                self.draw_chip_btn(
                    pm,
                    s,
                    vm,
                    lx,
                    by + bh - 34.0,
                    lw * 0.58,
                    24.0,
                    if en { "Allow Firewall" } else { "Buka Firewall" },
                    false,
                    AppAction::AllowFirewall,
                    hits,
                );
                self.draw_chip_btn(
                    pm,
                    s,
                    vm,
                    lx + lw * 0.62,
                    by + bh - 34.0,
                    lw * 0.38,
                    24.0,
                    "Reset QR",
                    false,
                    AppAction::ResetQrSession,
                    hits,
                );
            } else {
                self.draw_chip_btn(
                    pm,
                    s,
                    vm,
                    lx + (lw - 96.0) * 0.5,
                    by + bh - 34.0,
                    96.0,
                    24.0,
                    "Reset QR",
                    false,
                    AppAction::ResetQrSession,
                    hits,
                );
            }
        } else {
            let mid_x = x + left_w * 0.5;
            self.fill_rounded(pm, s, mid_x - 28.0, by + 92.0, 56.0, 56.0, 16.0, C_SUBTLE);
            self.draw_nav_icon(pm, s, 1, mid_x, by + 120.0, C_INK);
            self.draw_text(pm, s, if en { "Offline Transfer" } else { "Transfer Offline" }, lx, by + 174.0, lw, 14.5, true, C_INK, Align::Center);
            self.draw_text(pm, s, if en { "Send files and text to your" } else { "Kirim file & pesan ke HP" }, lx, by + 198.0, lw, 11.8, false, C_MUTED, Align::Center);
            self.draw_text(pm, s, if en { "phone with zero internet." } else { "tanpa router atau internet." }, lx, by + 215.0, lw, 11.8, false, C_MUTED, Align::Center);
            self.draw_primary_btn(
                pm,
                s,
                vm,
                lx + 10.0,
                by + 248.0,
                lw - 20.0,
                36.0,
                9.5,
                if en { "Start Direct Offline" } else { "Mulai Direct Offline" },
                AppAction::StartDirectOffline,
                hits,
            );
        }

        let rx_in = right_x + pad;
        let rw_in = right_w - pad * 2.0;

        let msg_lbl = if vm.notes.is_empty() {
            if en { "Messages".into() } else { "Pesan".into() }
        } else if en {
            format!("Messages ({})", vm.notes.len())
        } else {
            format!("Pesan ({})", vm.notes.len())
        };
        let file_lbl = if vm.files.is_empty() {
            if en { "Files".into() } else { "File".into() }
        } else if en {
            format!("Files ({})", vm.files.len())
        } else {
            format!("File ({})", vm.files.len())
        };

        let show_clear_notes = vm.transfer_pane == 1 && !vm.notes.is_empty();
        let seg_w = if vm.transfer_pane == 0 {
            rw_in - 108.0
        } else if show_clear_notes {
            rw_in - 90.0
        } else {
            rw_in
        };
        self.draw_segmented(
            pm,
            s,
            vm,
            rx_in,
            by + pad,
            seg_w,
            30.0,
            &[
                (&file_lbl, vm.transfer_pane == 0, AppAction::SetTransferPane(0)),
                (&msg_lbl, vm.transfer_pane == 1, AppAction::SetTransferPane(1)),
            ],
            hits,
        );
        if show_clear_notes {
            self.draw_secondary_btn(
                pm,
                s,
                vm,
                rx_in + rw_in - 82.0,
                by + pad,
                82.0,
                30.0,
                if en { "Clear" } else { "Bersihkan" },
                true,
                AppAction::ClearNotes,
                hits,
            );
        }

        if vm.transfer_pane == 0 {
            self.draw_secondary_btn(
                pm,
                s,
                vm,
                rx_in + rw_in - 100.0,
                by + pad,
                100.0,
                30.0,
                if en { "+ Save File" } else { "+ Simpan File" },
                false,
                AppAction::PickFiles,
                hits,
            );

            let list_y = by + 56.0;
            let list_h = bh - 92.0;
            if vm.files.is_empty() {
                self.fill_rounded(pm, s, rx_in, list_y + 10.0, rw_in, 124.0, 10.0, C_SUBTLE);
                self.draw_text(
                    pm,
                    s,
                    if en { "No files saved yet" } else { "Belum ada file tersimpan" },
                    rx_in + 16.0,
                    list_y + 62.0,
                    rw_in - 32.0,
                    13.2,
                    true,
                    C_INK,
                    Align::Center,
                );
                self.draw_text(
                    pm,
                    s,
                    if en { "Drop files here or click + Save File to keep them ready." } else { "Tarik file ke sini atau klik + Simpan File agar selalu siap pakai." },
                    rx_in + 16.0,
                    list_y + 84.0,
                    rw_in - 32.0,
                    11.5,
                    false,
                    C_MUTED,
                    Align::Center,
                );
            } else {
                let row_h = 54.0;
                let max_rows = (list_h / row_h).floor().max(1.0) as usize;
                let max_skip = vm.files.len().saturating_sub(max_rows);
                let skip = ((vm.scroll_y / row_h).max(0.0) as usize).min(max_skip);
                for (i, (id, name, bytes, incoming, shared)) in vm.files.iter().skip(skip).take(max_rows).enumerate() {
                    let ry = list_y + i as f32 * row_h;
                    if i > 0 {
                        self.fill_rect(pm, s, rx_in + 44.0, ry, rw_in - 44.0, 1.0, C_DIVIDER);
                    }
                    let has_share = paired && !*shared;
                    let actions_w = if has_share { 206.0 } else { 154.0 };
                    let text_w = (rw_in - 44.0 - actions_w - 8.0).max(60.0);
                    let open_w = 44.0 + text_w;
                    if vm.hover.is_some_and(|(hx, hy)| {
                        hx >= rx_in && hx <= rx_in + open_w && hy >= ry + 4.0 && hy <= ry + row_h - 4.0
                    }) {
                        self.fill_rounded(pm, s, rx_in - 4.0, ry + 4.0, open_w + 6.0, row_h - 8.0, 8.0, C_SUBTLE);
                    }
                    self.fill_rounded(pm, s, rx_in, ry + 10.0, 34.0, 34.0, 8.0, C_SUBTLE);
                    let ext = file_ext_chip(name);
                    self.draw_text(pm, s, &ext, rx_in, ry + 27.0, 34.0, 9.2, true, C_INK, Align::Center);

                    self.draw_text(pm, s, name, rx_in + 44.0, ry + 19.0, text_w, 12.4, true, C_INK, Align::Left);
                    let tag = if *shared {
                        if en { "Shared" } else { "Dibagikan" }
                    } else if *incoming {
                        if en { "From Phone" } else { "Dari HP" }
                    } else if en {
                        "Saved"
                    } else {
                        "Tersimpan"
                    };
                    self.draw_text(pm, s, &format!("{} · {tag}", format_bytes(*bytes)), rx_in + 44.0, ry + 36.0, text_w, 10.8, false, C_FAINT, Align::Left);
                    hits.push(Hit {
                        x: rx_in,
                        y: ry + 4.0,
                        w: open_w,
                        h: row_h - 8.0,
                        action: AppAction::OpenFile(id.clone(), name.clone()),
                    });

                    let mut bx = rx_in + rw_in;
                    bx -= 46.0;
                    self.draw_chip_btn(pm, s, vm, bx, ry + 14.0, 46.0, 26.0, if en { "Del" } else { "Hapus" }, true, AppAction::DeleteFile(id.clone()), hits);
                    bx -= 54.0;
                    self.draw_chip_btn(pm, s, vm, bx, ry + 14.0, 50.0, 26.0, if en { "Save" } else { "Simpan" }, false, AppAction::SaveFile(id.clone(), name.clone()), hits);
                    bx -= 50.0;
                    self.draw_chip_btn(pm, s, vm, bx, ry + 14.0, 46.0, 26.0, if en { "Copy" } else { "Salin" }, false, AppAction::CopyFile(id.clone(), name.clone()), hits);
                    if has_share {
                        bx -= 52.0;
                        self.draw_chip_btn(pm, s, vm, bx, ry + 14.0, 48.0, 26.0, if en { "Share" } else { "Kirim" }, false, AppAction::ShareFile(id.clone()), hits);
                    }
                }
            }

            self.draw_text(
                pm,
                s,
                if en { "Drag files in or out, click to open, or Copy + Ctrl+V." } else { "Seret file masuk/keluar, klik buka, atau Salin + Ctrl+V." },
                rx_in,
                by + bh - 20.0,
                rw_in,
                10.6,
                false,
                C_FAINT,
                Align::Center,
            );
        } else {
            let chat_y = by + 56.0;
            let composer_y = by + bh - 50.0;
            let chat_h = composer_y - chat_y - 10.0;

            self.fill_rounded(pm, s, rx_in, chat_y, rw_in, chat_h, 10.0, (250, 250, 248, 255));
            self.stroke_rounded(pm, s, rx_in, chat_y, rw_in, chat_h, 10.0, 1.0, C_DIVIDER);

            if vm.notes.is_empty() {
                let empty = if paired {
                    if en { "Write a message below and press Enter." } else { "Ketik pesan di bawah lalu tekan Enter." }
                } else if en {
                    "Connect your phone first to exchange text."
                } else {
                    "Sambungkan HP dulu untuk berkirim teks."
                };
                self.draw_text(pm, s, empty, rx_in + 16.0, chat_y + chat_h * 0.5, rw_in - 32.0, 12.0, false, C_FAINT, Align::Center);
            } else {
                let slot_h = 54.0;
                let max_vis = (chat_h / slot_h).floor().max(1.0) as usize;
                let total = vm.notes.len();
                let start = total.saturating_sub(max_vis);
                let mut my = chat_y + 14.0;

                for (id, incoming, text) in &vm.notes[start..] {
                    let max_bw = rw_in - 86.0;
                    let text_w = self.measure_text(text, 12.4, false, s).min(max_bw - 28.0);
                    let bw = (text_w + 30.0).clamp(58.0, max_bw.max(58.0));
                    let bh_msg = 34.0;

                    if *incoming {
                        let bx = rx_in + 12.0;
                        self.draw_text(pm, s, if en { "Phone" } else { "HP" }, bx + 4.0, my + 5.0, 60.0, 10.0, false, C_FAINT, Align::Left);
                        self.fill_rounded(pm, s, bx, my + 13.0, bw, bh_msg, 13.0, C_TROUGH);
                        self.draw_text(pm, s, text, bx + 13.0, my + 30.0, bw - 22.0, 12.4, false, C_INK, Align::Left);
                        hits.push(Hit { x: bx, y: my + 13.0, w: bw, h: bh_msg, action: AppAction::CopyText(text.clone()) });
                        self.draw_chip_btn(pm, s, vm, bx + bw + 6.0, my + 17.0, 26.0, 26.0, "×", true, AppAction::DeleteNote(id.clone()), hits);
                    } else {
                        let bx = rx_in + rw_in - 12.0 - bw;
                        self.draw_text(pm, s, "Laptop", bx, my + 5.0, bw - 4.0, 10.0, false, C_FAINT, Align::Right);
                        self.fill_rounded(pm, s, bx, my + 13.0, bw, bh_msg, 13.0, C_INK);
                        self.draw_text(pm, s, text, bx + 13.0, my + 30.0, bw - 22.0, 12.4, false, C_CARD, Align::Left);
                        hits.push(Hit { x: bx, y: my + 13.0, w: bw, h: bh_msg, action: AppAction::CopyText(text.clone()) });
                        self.draw_chip_btn(pm, s, vm, bx - 32.0, my + 17.0, 26.0, 26.0, "×", true, AppAction::DeleteNote(id.clone()), hits);
                    }
                    my += slot_h;
                }
            }

            let send_w = 68.0;
            let input_w = rw_in - send_w - 8.0;
            self.fill_rounded(pm, s, rx_in, composer_y, input_w, 36.0, 10.0, C_SUBTLE);
            self.stroke_rounded(
                pm,
                s,
                rx_in,
                composer_y,
                input_w,
                36.0,
                10.0,
                if vm.note_focused { 1.5 } else { 1.0 },
                if vm.note_focused { C_INK } else { C_BORDER },
            );
            let shown = if vm.note_focused {
                format!("{}|", vm.note_draft)
            } else if vm.note_draft.is_empty() {
                if en { "Write or paste text (Ctrl+V)…".into() } else { "Tulis atau tempel teks (Ctrl+V)…".into() }
            } else {
                vm.note_draft.clone()
            };
            let col = if vm.note_draft.is_empty() && !vm.note_focused { C_FAINT } else { C_INK };
            self.draw_text(pm, s, &shown, rx_in + 12.0, composer_y + 18.0, input_w - 24.0, 12.4, false, col, Align::Left);
            hits.push(Hit { x: rx_in, y: composer_y, w: input_w, h: 36.0, action: AppAction::FocusNoteInput });

            self.draw_primary_btn(pm, s, vm, rx_in + rw_in - send_w, composer_y, send_w, 36.0, 10.0, if en { "Send" } else { "Kirim" }, AppAction::SendNote, hits);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_agent_view(&mut self, pm: &mut Pixmap, s: f32, vm: &AppVm, x: f32, y: f32, w: f32, _h: f32, hits: &mut Vec<Hit>) {
        let en = vm.config.is_en();
        self.draw_text(pm, s, "AI Agent", x, y + 14.0, 260.0, 19.5, true, C_INK, Align::Left);

        let c1y = y + 42.0;
        let c1h = 242.0;
        self.fill_rounded(pm, s, x, c1y, w, c1h, 12.0, C_CARD);
        self.stroke_rounded(pm, s, x, c1y, w, c1h, 12.0, 1.0, C_BORDER);

        self.draw_text(pm, s, "Model Context Protocol (MCP v2 · 11 Tools)", x + 18.0, c1y + 24.0, w - 180.0, 13.6, true, C_INK, Align::Left);
        self.draw_text(
            pm,
            s,
            if en { "Drop files, read phone notes, control timer/media/volume, todos, and live status." } else { "Kirim file, baca catatan HP, kontrol timer/media/volume, todo, dan cek status live." },
            x + 18.0,
            c1y + 42.0,
            w - 180.0,
            11.0,
            false,
            C_MUTED,
            Align::Left,
        );
        self.draw_primary_btn(
            pm,
            s,
            vm,
            x + w - 146.0,
            c1y + 16.0,
            128.0,
            32.0,
            8.5,
            if en { "Copy Config" } else { "Salin Config" },
            AppAction::CopyMcpConfig,
            hits,
        );

        let bx = x + 18.0;
        let by = c1y + 62.0;
        let bw = w - 36.0;
        let bh = 160.0;
        self.fill_rounded(pm, s, bx, by, bw, bh, 10.0, C_CODE_BG);

        let lines: [(&str, bool); 8] = [
            ("{", false),
            ("  \"mcpServers\": {", false),
            ("    \"luna-land\": {", true),
            ("      \"command\": \"...\\\\Luna Land.exe\",", true),
            ("      \"args\": [\"--mcp\"]", true),
            ("    }", false),
            ("  }", false),
            ("}", false),
        ];
        for (i, (line, bright)) in lines.into_iter().enumerate() {
            self.draw_text(
                pm,
                s,
                line,
                bx + 16.0,
                by + 20.0 + i as f32 * 17.5,
                bw - 32.0,
                11.6,
                false,
                if bright { C_CODE_FG } else { C_CODE_DIM },
                Align::Left,
            );
        }

        let c2y = c1y + c1h + 14.0;
        let c2h = 212.0;
        self.fill_rounded(pm, s, x, c2y, w, c2h, 12.0, C_CARD);
        self.stroke_rounded(pm, s, x, c2y, w, c2h, 12.0, 1.0, C_BORDER);

        self.draw_text(pm, s, if en { "CLI Shortcuts" } else { "Perintah Terminal Cepat" }, x + 18.0, c2y + 22.0, 260.0, 13.5, true, C_INK, Align::Left);
        self.draw_text(pm, s, if en { "Click any row to copy" } else { "Klik baris untuk menyalin" }, x + w - 180.0, c2y + 22.0, 162.0, 11.0, false, C_FAINT, Align::Right);

        let cmds: [(&str, &str); 4] = [
            (
                "luna-land send ./build.apk --open",
                if en { "Stage file to Phone Transfer and open QR" } else { "Taruh file ke Transfer HP lalu buka QR" },
            ),
            (
                "luna-land status -t \"Building\" -p 70",
                if en { "Show live progress pill inside Dynamic Island" } else { "Tampilkan progres live di Dynamic Island" },
            ),
            (
                "luna-land timer start -m 25",
                if en { "Start Pomodoro timer or use media/volume" } else { "Mulai timer fokus atau kontrol media/volume" },
            ),
            (
                "luna-land todo add -t \"Fix issue\"",
                if en { "Add task to Luna Land Todo (syncs live)" } else { "Tambah tugas ke Todo Luna Land (sinkron live)" },
            ),
        ];

        for (i, (cmd, desc)) in cmds.into_iter().enumerate() {
            let ry = c2y + 38.0 + i as f32 * 42.0;
            if in_rect(vm.hover, x, ry, w, 42.0) {
                self.fill_rounded(pm, s, x + 4.0, ry + 2.0, w - 8.0, 38.0, 8.0, C_ROW_HOV);
            }
            if i > 0 {
                self.fill_rect(pm, s, x + 18.0, ry, w - 36.0, 1.0, C_DIVIDER);
            }
            self.draw_text(pm, s, cmd, x + 18.0, ry + 15.0, w - 110.0, 11.6, true, C_INK, Align::Left);
            self.draw_text(pm, s, desc, x + 18.0, ry + 29.0, w - 110.0, 10.6, false, C_MUTED, Align::Left);
            self.draw_chip_btn(pm, s, vm, x + w - 70.0, ry + 8.0, 52.0, 26.0, if en { "Copy" } else { "Salin" }, false, AppAction::CopyText(cmd.into()), hits);
            hits.push(Hit { x, y: ry, w: w - 80.0, h: 42.0, action: AppAction::CopyText(cmd.into()) });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_update_view(&mut self, pm: &mut Pixmap, s: f32, vm: &AppVm, x: f32, y: f32, w: f32, _h: f32, hits: &mut Vec<Hit>) {
        let en = vm.config.is_en();
        self.draw_text(pm, s, if en { "Updates" } else { "Pembaruan" }, x, y + 14.0, 260.0, 19.5, true, C_INK, Align::Left);

        let c1y = y + 42.0;
        let c1h = 114.0;
        self.fill_rounded(pm, s, x, c1y, w, c1h, 12.0, C_CARD);
        self.stroke_rounded(pm, s, x, c1y, w, c1h, 12.0, 1.0, C_BORDER);

        let mark_buf = self.mark_rgba.2.clone();
        self.blit_rgba(pm, s, &mark_buf, self.mark_rgba.0, self.mark_rgba.1, x + 18.0, c1y + 20.0, 48.0, 48.0);

        self.draw_text(pm, s, "Luna Land", x + 80.0, c1y + 32.0, w - 250.0, 15.0, true, C_INK, Align::Left);
        self.draw_text(pm, s, &format!("v{APP_VERSION} · {}", vm.config.update_repo), x + 80.0, c1y + 52.0, w - 250.0, 11.6, false, C_MUTED, Align::Left);

        if let AppUpdateState::Available(ref r) = vm.update_state {
            if r.asset_url.is_some() {
                self.draw_primary_btn(pm, s, vm, x + w - 154.0, c1y + 26.0, 136.0, 34.0, 9.0, if en { "Update Now" } else { "Update Sekarang" }, AppAction::InstallUpdate, hits);
            } else {
                self.draw_primary_btn(pm, s, vm, x + w - 140.0, c1y + 26.0, 122.0, 34.0, 9.0, if en { "Open Release" } else { "Buka Rilis" }, AppAction::OpenReleaseUrl, hits);
            }
        } else if let AppUpdateState::Downloading(pct) = vm.update_state {
            self.fill_rounded(pm, s, x + w - 144.0, c1y + 26.0, 126.0, 34.0, 9.0, C_SUBTLE);
            self.stroke_rounded(pm, s, x + w - 144.0, c1y + 26.0, 126.0, 34.0, 9.0, 1.0, C_BORDER);
            let lbl = if en { format!("Updating {pct}%") } else { format!("Mengunduh {pct}%") };
            self.draw_text(pm, s, &lbl, x + w - 144.0, c1y + 43.0, 126.0, 12.0, true, C_MUTED, Align::Center);
        } else if matches!(vm.update_state, AppUpdateState::Checking) {
            self.fill_rounded(pm, s, x + w - 144.0, c1y + 26.0, 126.0, 34.0, 9.0, C_SUBTLE);
            self.stroke_rounded(pm, s, x + w - 144.0, c1y + 26.0, 126.0, 34.0, 9.0, 1.0, C_BORDER);
            self.draw_text(pm, s, if en { "Checking..." } else { "Memeriksa..." }, x + w - 144.0, c1y + 43.0, 126.0, 12.0, true, C_MUTED, Align::Center);
        } else {
            self.draw_primary_btn(pm, s, vm, x + w - 144.0, c1y + 26.0, 126.0, 34.0, 9.0, if en { "Check Update" } else { "Cek Pembaruan" }, AppAction::CheckUpdate, hits);
        }

        if let AppUpdateState::Downloading(pct) = vm.update_state {
            let py = c1y + 84.0;
            let bw = w - 148.0;
            self.fill_rounded(pm, s, x + 80.0, py + 4.0, bw, 6.0, 3.0, C_TROUGH);
            self.fill_rounded(pm, s, x + 80.0, py + 4.0, bw * (pct as f32 / 100.0), 6.0, 3.0, C_INK);
            self.draw_text(pm, s, &format!("{pct}%"), x + w - 58.0, py + 7.0, 40.0, 11.5, true, C_INK, Align::Right);
        } else {
            let st_txt = match &vm.update_state {
                AppUpdateState::Idle => if en { "Checks GitHub Releases directly via native HTTPS." } else { "Memeriksa rilis terbaru langsung dari GitHub Releases." }.into(),
                AppUpdateState::Checking => if en { "Checking for updates…" } else { "Memeriksa pembaruan…" }.into(),
                AppUpdateState::UpToDate => if en { "You are on the latest version." } else { "Kamu sudah memakai versi terbaru." }.into(),
                AppUpdateState::Available(r) => format!("v{} {} · {}", r.latest_version, if en { "available" } else { "tersedia" }, r.notes),
                AppUpdateState::Downloading(_) => String::new(),
                AppUpdateState::Error(e) => e.clone(),
            };
            let st_col = match &vm.update_state {
                AppUpdateState::Error(_) => C_DANGER,
                AppUpdateState::Available(_) | AppUpdateState::UpToDate => C_INK,
                _ => C_FAINT,
            };
            self.draw_text(pm, s, &st_txt, x + 80.0, c1y + 86.0, w - 98.0, 11.8, false, st_col, Align::Left);
        }

        let c2y = c1y + c1h + 12.0;
        let row_h = 54.0;
        let c2h = row_h * 5.0;
        self.fill_rounded(pm, s, x, c2y, w, c2h, 12.0, C_CARD);
        self.stroke_rounded(pm, s, x, c2y, w, c2h, 12.0, 1.0, C_BORDER);

        self.draw_text(pm, s, "GitHub Open Source", x + 18.0, c2y + 19.0, 260.0, 13.2, true, C_INK, Align::Left);
        self.draw_text(pm, s, if en { "Star the repo or report an issue on GitHub" } else { "Beri Star atau laporkan bug di GitHub" }, x + 18.0, c2y + 37.0, 280.0, 11.4, false, C_MUTED, Align::Left);
        self.draw_primary_btn(pm, s, vm, x + w - 216.0, c2y + 9.0, 116.0, 36.0, 9.0, "★ Star GitHub", AppAction::OpenGithubUrl, hits);
        self.draw_secondary_btn(pm, s, vm, x + w - 92.0, c2y + 9.0, 74.0, 36.0, if en { "Issue" } else { "Lapor" }, false, AppAction::OpenGithubIssuesUrl, hits);

        let r1y = c2y + row_h;
        self.fill_rect(pm, s, x + 18.0, r1y, w - 36.0, 1.0, C_DIVIDER);
        self.draw_text(pm, s, if en { "Support Developer" } else { "Trakteer Developer" }, x + 18.0, r1y + 19.0, 280.0, 13.2, true, C_INK, Align::Left);
        self.draw_text(pm, s, "sociabuzz.com/aezrayt/tribe", x + 18.0, r1y + 37.0, 280.0, 11.4, false, C_MUTED, Align::Left);
        self.draw_primary_btn(pm, s, vm, x + w - 154.0, r1y + 9.0, 136.0, 36.0, 9.0, if en { "♥ Support / Tip" } else { "♥ Trakteer Kopi" }, AppAction::OpenSupportUrl, hits);

        let r2y = r1y + row_h;
        self.fill_rect(pm, s, x + 18.0, r2y, w - 36.0, 1.0, C_DIVIDER);
        self.draw_text(pm, s, if en { "Screenshots Folder" } else { "Folder Screenshot" }, x + 18.0, r2y + 19.0, 300.0, 12.8, true, C_INK, Align::Left);
        self.draw_text(pm, s, "Pictures\\Lunare", x + 18.0, r2y + 36.0, 300.0, 11.2, false, C_MUTED, Align::Left);
        self.draw_secondary_btn(pm, s, vm, x + w - 116.0, r2y + 11.0, 98.0, 32.0, if en { "Open Folder" } else { "Buka Folder" }, false, AppAction::OpenPictures, hits);

        let r3y = r2y + row_h;
        self.fill_rect(pm, s, x + 18.0, r3y, w - 36.0, 1.0, C_DIVIDER);
        self.draw_text(pm, s, if en { "Settings Backup" } else { "Cadangan Setelan" }, x + 18.0, r3y + 19.0, 300.0, 12.8, true, C_INK, Align::Left);
        self.draw_text(pm, s, if en { "Import or export configuration as JSON" } else { "Simpan atau pulihkan setelan sebagai JSON" }, x + 18.0, r3y + 36.0, 340.0, 11.2, false, C_MUTED, Align::Left);
        self.draw_secondary_btn(pm, s, vm, x + w - 166.0, r3y + 11.0, 70.0, 32.0, if en { "Import" } else { "Impor" }, false, AppAction::ImportJson, hits);
        self.draw_secondary_btn(pm, s, vm, x + w - 88.0, r3y + 11.0, 70.0, 32.0, if en { "Export" } else { "Ekspor" }, false, AppAction::ExportJson, hits);

        let r4y = r3y + row_h;
        self.fill_rect(pm, s, x + 18.0, r4y, w - 36.0, 1.0, C_DIVIDER);
        self.draw_text(pm, s, if en { "Quit Application" } else { "Tutup Aplikasi" }, x + 18.0, r4y + 19.0, 300.0, 12.8, true, C_INK, Align::Left);
        self.draw_text(pm, s, if en { "Stops both Dynamic Island and companion window" } else { "Hentikan Dynamic Island dan jendela aplikasi" }, x + 18.0, r4y + 36.0, 360.0, 11.2, false, C_MUTED, Align::Left);
        self.draw_secondary_btn(pm, s, vm, x + w - 116.0, r4y + 11.0, 98.0, 32.0, if en { "Quit" } else { "Keluar" }, true, AppAction::QuitAll, hits);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_guide_view(&mut self, pm: &mut Pixmap, s: f32, vm: &AppVm, step: u8, x: f32, y: f32, w: f32, h: f32, hits: &mut Vec<Hit>) {
        let en = vm.config.is_en();
        let step = step.min(3);

        let g_title = if en { "Quick Guide" } else { "Panduan Singkat" };
        let g_title_w = self.measure_text(g_title, 19.5, true, s);
        self.draw_text(pm, s, g_title, x, y + 14.0, 220.0, 19.5, true, C_INK, Align::Left);
        let chip_x = x + g_title_w + 12.0;
        self.fill_rounded(pm, s, chip_x, y + 3.0, 44.0, 22.0, 11.0, C_TROUGH);
        self.draw_text(pm, s, &format!("{} / 4", step + 1), chip_x, y + 14.0, 44.0, 11.0, true, C_MUTED, Align::Center);
        self.draw_secondary_btn(pm, s, vm, x + w - 76.0, y - 1.0, 76.0, 30.0, if en { "Skip" } else { "Lewati" }, false, AppAction::FinishGuide, hits);

        let vis_y = y + 42.0;
        let vis_h = 160.0;
        self.fill_rounded(pm, s, x, vis_y, w, vis_h, 12.0, C_CARD);
        self.stroke_rounded(pm, s, x, vis_y, w, vis_h, 12.0, 1.0, C_BORDER);
        let mid_x = x + w * 0.5;
        let mid_y = vis_y + vis_h * 0.5;

        match step {
            0 => {
                let bw = 258.0;
                let bh = 114.0;
                let lx = x + 28.0;
                let rx = x + w - 28.0 - bw;
                let by = vis_y + 23.0;

                self.fill_rounded(pm, s, lx, by, bw, bh, 10.0, C_SUBTLE);
                self.fill_rounded(pm, s, lx + 34.0, by + 22.0, 190.0, 32.0, 16.0, C_INK);
                self.fill_rounded(pm, s, lx + 42.0, by + 28.0, 20.0, 20.0, 6.0, (76, 80, 88, 255));
                self.draw_text(pm, s, "Ngapain Repot", lx + 68.0, by + 38.0, 114.0, 10.6, true, C_CARD, Align::Center);
                for (bi, bh_bar) in [(0, 6.0), (1, 12.0), (2, 8.0), (3, 10.0)] {
                    self.fill_rounded(pm, s, lx + 196.0 + bi as f32 * 4.5, by + 38.0 - bh_bar * 0.5, 2.4, bh_bar, 1.2, (230, 230, 224, 255));
                }
                self.draw_text(pm, s, if en { "Hover to open smoothly" } else { "Arahkan kursor untuk buka" }, lx + 8.0, by + 84.0, bw - 16.0, 11.4, true, C_MUTED, Align::Center);

                self.fill_rounded(pm, s, rx, by, bw, bh, 10.0, C_SUBTLE);
                self.fill_rounded(pm, s, rx + 82.0, by, 94.0, 14.0, 6.0, C_INK);
                self.fill_rect(pm, s, rx + 82.0, by, 94.0, 6.0, C_INK);
                self.fill_rounded(pm, s, rx + 115.0, by + 6.0, 28.0, 2.6, 1.3, (172, 172, 178, 255));
                self.stroke_circle(pm, s, rx + bw * 0.5, by + 44.0, 11.0, 1.3, C_BORDER_HI);
                self.fill_circle(pm, s, rx + bw * 0.5, by + 44.0, 4.5, C_INK);
                self.draw_text(pm, s, if en { "Double-click to shrink" } else { "Klik 2x agar mengecil tipis" }, rx + 8.0, by + 84.0, bw - 16.0, 11.4, true, C_MUTED, Align::Center);
            }
            1 => {
                self.fill_rounded(pm, s, mid_x - 134.0, mid_y - 38.0, 268.0, 38.0, 19.0, C_INK);
                self.stroke_polyline(pm, s, &[(mid_x - 114.0, mid_y - 22.0), (mid_x - 109.0, mid_y - 22.0), (mid_x - 104.0, mid_y - 26.0), (mid_x - 104.0, mid_y - 12.0), (mid_x - 109.0, mid_y - 16.0), (mid_x - 114.0, mid_y - 16.0), (mid_x - 114.0, mid_y - 22.0)], 1.4, C_CARD);
                self.fill_rounded(pm, s, mid_x - 90.0, mid_y - 22.0, 166.0, 6.0, 3.0, (66, 66, 70, 255));
                self.fill_rounded(pm, s, mid_x - 90.0, mid_y - 22.0, 120.0, 6.0, 3.0, C_CARD);
                self.draw_text(pm, s, "72%", mid_x + 84.0, mid_y - 19.0, 38.0, 11.4, true, C_CARD, Align::Center);

                let chips = if en { ["Volume HUD", "System Monitor", "Ping Test", "Downloads"] } else { ["HUD Suara", "Monitor Sistem", "Test Ping", "Unduhan"] };
                let chip_w = 104.0;
                let total_cw = chips.len() as f32 * chip_w + (chips.len() as f32 - 1.0) * 10.0;
                let mut cx0 = mid_x - total_cw * 0.5;
                for label in chips {
                    self.fill_rounded(pm, s, cx0, mid_y + 18.0, chip_w, 28.0, 14.0, C_SUBTLE);
                    self.draw_text(pm, s, label, cx0, mid_y + 32.0, chip_w, 11.2, true, C_MUTED, Align::Center);
                    cx0 += chip_w + 10.0;
                }
            }
            2 => {
                self.fill_rounded(pm, s, mid_x - 196.0, mid_y - 28.0, 122.0, 38.0, 19.0, C_INK);
                self.draw_text(pm, s, "Direct Offline", mid_x - 190.0, mid_y - 9.0, 110.0, 11.6, true, C_CARD, Align::Center);

                self.draw_nav_icon(pm, s, 1, mid_x, mid_y - 9.0, C_INK);

                self.fill_rounded(pm, s, mid_x + 74.0, mid_y - 28.0, 122.0, 38.0, 19.0, C_SUBTLE);
                self.stroke_rounded(pm, s, mid_x + 74.0, mid_y - 28.0, 122.0, 38.0, 19.0, 1.0, C_BORDER_HI);
                self.draw_text(pm, s, "AI Agent MCP", mid_x + 80.0, mid_y - 9.0, 110.0, 11.6, true, C_INK, Align::Center);

                self.draw_text(
                    pm,
                    s,
                    if en { "Offline Wi-Fi Direct phone transfer and native AI agent bridge" } else { "Transfer HP offline lewat Wi-Fi Direct dan integrasi AI Agent" },
                    x + 24.0,
                    mid_y + 34.0,
                    w - 48.0,
                    11.8,
                    false,
                    C_MUTED,
                    Align::Center,
                );
            }
            _ => {
                let mark_buf = self.mark_rgba.2.clone();
                self.blit_rgba(pm, s, &mark_buf, self.mark_rgba.0, self.mark_rgba.1, mid_x - 27.0, vis_y + 22.0, 54.0, 54.0);
                self.draw_text(pm, s, if en { "Luna Land is ready" } else { "Luna Land siap dipakai" }, x + 24.0, vis_y + 98.0, w - 48.0, 16.0, true, C_INK, Align::Center);

                let specs = ["Native Rust", "144 Hz VSync", "Offline Transfer"];
                let sw = 108.0;
                let total_sw = 3.0 * sw + 20.0;
                let mut sx0 = mid_x - total_sw * 0.5;
                for spec in specs {
                    self.fill_rounded(pm, s, sx0, vis_y + 118.0, sw, 24.0, 12.0, C_SUBTLE);
                    self.draw_text(pm, s, spec, sx0, vis_y + 130.0, sw, 10.8, true, C_MUTED, Align::Center);
                    sx0 += sw + 10.0;
                }
            }
        }

        let list_y = vis_y + vis_h + 14.0;
        let list_h = 202.0;
        self.fill_rounded(pm, s, x, list_y, w, list_h, 12.0, C_CARD);
        self.stroke_rounded(pm, s, x, list_y, w, list_h, 12.0, 1.0, C_BORDER);

        let (title, tips): (&str, [&str; 3]) = match step {
            0 => (
                if en { "Dynamic Island Gestures" } else { "Gestur Dynamic Island" },
                if en {
                    [
                        "Hover over the Island to smoothly open music controls and live lyrics.",
                        "Double-click anytime to shrink it into a slim top bar (keeps Chrome '+' clear).",
                        "Scroll the mouse wheel over the Island to adjust volume instantly.",
                    ]
                } else {
                    [
                        "Arahkan kursor ke Island untuk otomatis membuka musik dan lirik live.",
                        "Klik 2x kapan saja agar mengecil tipis di tepi atas (tombol '+' Chrome aman).",
                        "Scroll roda mouse di atas Island untuk mengatur volume suara seketika.",
                    ]
                },
            ),
            1 => (
                if en { "Apple HUD, Live Downloads & System" } else { "HUD Eksklusif, Unduhan & Sistem" },
                if en {
                    [
                        "Volume, Charger, and Brightness show in the Island while hiding Windows' popup.",
                        "Open Controls for live CPU and RAM, Ping test, and Lock, Sleep, or Shutdown.",
                        "Active Chrome, Edge, or Firefox downloads appear live with real-time speed.",
                    ]
                } else {
                    [
                        "Suara, Charger, dan Kecerahan muncul di Island tanpa popup bawaan Windows.",
                        "Buka tab Kontrol untuk cek CPU & RAM, Test Ping, serta Lock, Sleep, atau Shutdown.",
                        "Unduhan aktif Chrome, Edge, dan Firefox tampil live beserta kecepatannya.",
                    ]
                },
            ),
            2 => (
                if en { "Offline Transfer & AI Agent Bridge" } else { "Transfer Offline & AI Agent" },
                if en {
                    [
                        "Use Direct Offline in Phone Transfer to send files and text with zero internet.",
                        "Drag and drop any file straight onto Dynamic Island to stage it for your phone.",
                        "Copy the MCP config in the AI Agent tab so coding agents can drop builds here.",
                    ]
                } else {
                    [
                        "Pakai Direct Offline di Transfer HP untuk kirim file dan teks tanpa internet.",
                        "Tarik file langsung ke Dynamic Island untuk langsung dimasukkan ke antrean.",
                        "Salin config di tab AI Agent agar AI bisa menaruh hasil projek ke HP.",
                    ]
                },
            ),
            _ => (
                if en { "Lightweight & Always Ready" } else { "Ringan & Selalu Siap" },
                if en {
                    [
                        "Starts quietly in the background whenever Windows boots.",
                        "Right-click the Island or tray icon anytime for settings and 1-click updates.",
                        "Reopen this guide anytime from the Guide item in the left sidebar.",
                    ]
                } else {
                    [
                        "Aktif otomatis dan ringan di latar belakang setiap Windows dinyalakan.",
                        "Klik kanan Island atau ikon tray kapan saja untuk setelan dan update 1-klik.",
                        "Panduan ini bisa dibuka lagi kapan saja dari menu Panduan di sebelah kiri.",
                    ]
                },
            ),
        };

        self.draw_text(pm, s, title, x + 18.0, list_y + 24.0, w - 36.0, 14.2, true, C_INK, Align::Left);
        for (i, line) in tips.into_iter().enumerate() {
            let ry = list_y + 44.0 + i as f32 * 50.0;
            if i > 0 {
                self.fill_rect(pm, s, x + 52.0, ry, w - 70.0, 1.0, C_DIVIDER);
            }
            self.fill_rounded(pm, s, x + 18.0, ry + 13.0, 24.0, 24.0, 7.0, C_SUBTLE);
            self.draw_text(pm, s, &(i + 1).to_string(), x + 18.0, ry + 25.0, 24.0, 11.4, true, C_INK, Align::Center);
            self.draw_text(pm, s, line, x + 52.0, ry + 25.0, w - 70.0, 12.2, false, C_MUTED, Align::Left);
        }

        let by = y + h - 36.0;
        if step > 0 {
            self.draw_secondary_btn(pm, s, vm, x, by, 92.0, 34.0, if en { "Back" } else { "Kembali" }, false, AppAction::GuideStep(step - 1), hits);
        }

        let mut dx = mid_x - 27.0;
        for i in 0..4u8 {
            let dw = if i == step { 20.0 } else { 6.0 };
            self.fill_rounded(pm, s, dx, by + 14.5, dw, 5.0, 2.5, if i == step { C_INK } else { C_BORDER_HI });
            dx += dw + 6.0;
        }

        if step < 3 {
            self.draw_primary_btn(pm, s, vm, x + w - 108.0, by, 108.0, 34.0, 9.0, if en { "Next" } else { "Lanjut" }, AppAction::GuideStep(step + 1), hits);
        } else {
            self.draw_primary_btn(pm, s, vm, x + w - 164.0, by, 164.0, 34.0, 9.0, if en { "Start Using Luna Land" } else { "Mulai Pakai Luna Land" }, AppAction::FinishGuide, hits);
        }
    }

    fn draw_toggle(&self, pm: &mut Pixmap, s: f32, x: f32, y: f32, on: bool) {
        self.fill_rounded(pm, s, x, y, 38.0, 22.0, 11.0, if on { C_INK } else { (212, 212, 204, 255) });
        let kx = if on { x + 18.0 } else { x + 2.0 };
        self.fill_circle(pm, s, kx + 9.0, y + 11.0, 8.5, C_CARD);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_segmented(&mut self, pm: &mut Pixmap, s: f32, vm: &AppVm, x: f32, y: f32, w: f32, h: f32, items: &[(&str, bool, AppAction)], hits: &mut Vec<Hit>) {
        if items.is_empty() { return; }
        self.fill_rounded(pm, s, x, y, w, h, 8.5, C_TROUGH);
        let pad = 2.5;
        let seg_w = (w - pad * 2.0) / items.len() as f32;
        for (i, (label, active, action)) in items.iter().enumerate() {
            let sx = x + pad + i as f32 * seg_w;
            let sy = y + pad;
            let sh = h - pad * 2.0;
            let hov = in_rect(vm.hover, sx, sy, seg_w, sh);
            if *active {
                self.fill_rounded(pm, s, sx, sy, seg_w, sh, 6.5, C_CARD);
                self.stroke_rounded(pm, s, sx, sy, seg_w, sh, 6.5, 0.8, (218, 218, 212, 255));
            }
            let col = if *active || hov { C_INK } else { C_MUTED };
            self.draw_text(pm, s, label, sx + 4.0, sy + sh * 0.5, seg_w - 8.0, 11.8, *active, col, Align::Center);
            hits.push(Hit { x: sx, y: sy, w: seg_w, h: sh, action: action.clone() });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_primary_btn(&mut self, pm: &mut Pixmap, s: f32, vm: &AppVm, x: f32, y: f32, w: f32, h: f32, r: f32, label: &str, action: AppAction, hits: &mut Vec<Hit>) {
        let hov = in_rect(vm.hover, x, y, w, h);
        self.fill_rounded(pm, s, x, y, w, h, r, if hov { C_INK_HOV } else { C_INK });
        self.draw_text(pm, s, label, x + 6.0, y + h * 0.5, w - 12.0, 12.2, true, C_CARD, Align::Center);
        hits.push(Hit { x, y, w, h, action });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_secondary_btn(&mut self, pm: &mut Pixmap, s: f32, vm: &AppVm, x: f32, y: f32, w: f32, h: f32, label: &str, danger: bool, action: AppAction, hits: &mut Vec<Hit>) {
        let hov = in_rect(vm.hover, x, y, w, h);
        let bg = if danger && hov { C_DANGER_BG } else if hov { C_SUBTLE } else { C_CARD };
        let fg = if danger { C_DANGER } else { C_INK };
        self.fill_rounded(pm, s, x, y, w, h, 8.5, bg);
        self.stroke_rounded(pm, s, x, y, w, h, 8.5, 1.0, if hov { C_BORDER_HI } else { C_BORDER });
        self.draw_text(pm, s, label, x + 6.0, y + h * 0.5, w - 12.0, 12.0, true, fg, Align::Center);
        hits.push(Hit { x, y, w, h, action });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_chip_btn(&mut self, pm: &mut Pixmap, s: f32, vm: &AppVm, x: f32, y: f32, w: f32, h: f32, label: &str, danger: bool, action: AppAction, hits: &mut Vec<Hit>) {
        let hov = in_rect(vm.hover, x, y, w, h);
        let bg = if danger && hov { C_DANGER_BG } else if hov { C_TROUGH } else { C_SUBTLE };
        let fg = if danger { C_DANGER } else { C_INK };
        self.fill_rounded(pm, s, x, y, w, h, 7.0, bg);
        self.draw_text(pm, s, label, x + 4.0, y + h * 0.5, w - 8.0, 11.2, true, fg, Align::Center);
        hits.push(Hit { x, y, w, h, action });
    }

    fn draw_qr(&self, pm: &mut Pixmap, s: f32, vm: &AppVm, x: f32, y: f32, size: f32) {
        if vm.qr_side == 0 || vm.qr_cells.is_empty() { return; }
        let cell = size / vm.qr_side as f32;
        for r in 0..vm.qr_side {
            for c in 0..vm.qr_side {
                if vm.qr_cells[r * vm.qr_side + c] {
                    self.fill_rect(pm, s, x + c as f32 * cell, y + r as f32 * cell, cell.ceil(), cell.ceil(), C_INK);
                }
            }
        }
    }

    fn fill_rounded(&self, pm: &mut Pixmap, s: f32, x: f32, y: f32, w: f32, h: f32, r: f32, col: (u8, u8, u8, u8)) {
        if let Some(p) = rrect(x * s, y * s, w * s, h * s, r * s) {
            let mut paint = Paint::default();
            paint.set_color_rgba8(col.0, col.1, col.2, col.3);
            paint.anti_alias = true;
            pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    fn stroke_rounded(&self, pm: &mut Pixmap, s: f32, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, col: (u8, u8, u8, u8)) {
        let inset = width * 0.5;
        if let Some(p) = rrect((x + inset) * s, (y + inset) * s, (w - width) * s, (h - width) * s, (r - inset).max(0.0) * s) {
            let mut paint = Paint::default();
            paint.set_color_rgba8(col.0, col.1, col.2, col.3);
            paint.anti_alias = true;
            let st = Stroke { width: (width * s).max(1.0), ..Default::default() };
            pm.stroke_path(&p, &paint, &st, Transform::identity(), None);
        }
    }

    fn stroke_polyline(&self, pm: &mut Pixmap, s: f32, pts: &[(f32, f32)], width: f32, col: (u8, u8, u8, u8)) {
        if pts.len() < 2 { return; }
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0 * s, pts[0].1 * s);
        for &(px, py) in &pts[1..] {
            pb.line_to(px * s, py * s);
        }
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color_rgba8(col.0, col.1, col.2, col.3);
            paint.anti_alias = true;
            let st = Stroke {
                width: (width * s).max(1.0),
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            };
            pm.stroke_path(&path, &paint, &st, Transform::identity(), None);
        }
    }

    fn stroke_circle(&self, pm: &mut Pixmap, s: f32, cx: f32, cy: f32, r: f32, width: f32, col: (u8, u8, u8, u8)) {
        if let Some(p) = PathBuilder::from_circle(cx * s, cy * s, r * s) {
            let mut paint = Paint::default();
            paint.set_color_rgba8(col.0, col.1, col.2, col.3);
            paint.anti_alias = true;
            let st = Stroke { width: (width * s).max(1.0), ..Default::default() };
            pm.stroke_path(&p, &paint, &st, Transform::identity(), None);
        }
    }

    fn fill_rect(&self, pm: &mut Pixmap, s: f32, x: f32, y: f32, w: f32, h: f32, col: (u8, u8, u8, u8)) {
        if let Some(r) = Rect::from_xywh(x * s, y * s, (w * s).max(1.0), (h * s).max(1.0)) {
            let mut paint = Paint::default();
            paint.set_color_rgba8(col.0, col.1, col.2, col.3);
            pm.fill_rect(r, &paint, Transform::identity(), None);
        }
    }

    fn fill_circle(&self, pm: &mut Pixmap, s: f32, cx: f32, cy: f32, r: f32, col: (u8, u8, u8, u8)) {
        if let Some(p) = PathBuilder::from_circle(cx * s, cy * s, r * s) {
            let mut paint = Paint::default();
            paint.set_color_rgba8(col.0, col.1, col.2, col.3);
            paint.anti_alias = true;
            pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn blit_rgba(&self, pm: &mut Pixmap, s: f32, rgba: &[u8], sw: u32, sh: u32, x: f32, y: f32, w: f32, h: f32) {
        if sw == 0 || sh == 0 { return; }
        let dx0 = (x * s).round() as i32;
        let dy0 = (y * s).round() as i32;
        let dw = (w * s).round().max(1.0) as i32;
        let dh = (h * s).round().max(1.0) as i32;
        let pm_w = pm.width() as i32;
        let pm_h = pm.height() as i32;
        let dst = pm.data_mut();
        for py in 0..dh {
            let ty = dy0 + py;
            if ty < 0 || ty >= pm_h { continue; }
            let sy = ((py as f32 + 0.5) * (sh as f32 / dh as f32)).min((sh - 1) as f32) as u32;
            for px in 0..dw {
                let tx = dx0 + px;
                if tx < 0 || tx >= pm_w { continue; }
                let sx = ((px as f32 + 0.5) * (sw as f32 / dw as f32)).min((sw - 1) as f32) as u32;
                let si = ((sy * sw + sx) * 4) as usize;
                let sa = rgba[si + 3] as f32 / 255.0;
                if sa <= 0.01 { continue; }
                let di = ((ty * pm_w + tx) * 4) as usize;
                let inv = 1.0 - sa;
                dst[di] = (rgba[si] as f32 * sa + dst[di] as f32 * inv).clamp(0.0, 255.0) as u8;
                dst[di + 1] = (rgba[si + 1] as f32 * sa + dst[di + 1] as f32 * inv).clamp(0.0, 255.0) as u8;
                dst[di + 2] = (rgba[si + 2] as f32 * sa + dst[di + 2] as f32 * inv).clamp(0.0, 255.0) as u8;
                dst[di + 3] = 255;
            }
        }
    }

    fn glyph(&mut self, ch: char, px: f32, bold: bool) -> &CGlyph {
        let key = GKey { bold, px_x4: (px * 4.0).round() as u16, ch };
        let fr = &self.font_reg;
        let fb = &self.font_bold;
        self.glyphs.entry(key).or_insert_with(|| {
            let f = if bold { fb } else { fr };
            let has_local = ch.is_whitespace() || ch.is_control() || f.lookup_glyph_index(ch) != 0;
            if has_local {
                let (metrics, bitmap) = f.rasterize(ch, px);
                CGlyph { metrics, bitmap }
            } else if let Some(sg) = crate::win_system::rasterize_system_glyph(ch, px, if bold { 600 } else { 400 }) {
                CGlyph {
                    metrics: fontdue::Metrics {
                        xmin: sg.xmin,
                        ymin: sg.ymin,
                        width: sg.width,
                        height: sg.height,
                        advance_width: sg.advance_width,
                        advance_height: 0.0,
                        bounds: fontdue::OutlineBounds {
                            xmin: sg.xmin as f32,
                            ymin: sg.ymin as f32,
                            width: sg.width as f32,
                            height: sg.height as f32,
                        },
                    },
                    bitmap: sg.bitmap,
                }
            } else {
                let (metrics, bitmap) = f.rasterize(ch, px);
                CGlyph { metrics, bitmap }
            }
        })
    }

    fn measure_text(&mut self, text: &str, size: f32, bold: bool, s: f32) -> f32 {
        let px_size = (size * s).max(8.0);
        let mut total = 0.0f32;
        let mut prev: Option<char> = None;
        for ch in text.chars() {
            if let Some(p) = prev {
                let f = if bold { &self.font_bold } else { &self.font_reg };
                total += f.horizontal_kern(p, ch, px_size).unwrap_or(0.0);
            }
            total += self.glyph(ch, px_size, bold).metrics.advance_width;
            prev = Some(ch);
        }
        total / s.max(0.5)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(&mut self, pm: &mut Pixmap, s: f32, text: &str, x: f32, cy: f32, max_w: f32, size: f32, bold: bool, col: (u8, u8, u8, u8), align: Align) {
        if text.is_empty() || max_w <= 4.0 { return; }
        let px_size = (size * s).max(8.0);
        let max_px = max_w * s;
        let mut total = 0.0f32;
        let mut prev_m: Option<char> = None;
        for ch in text.chars() {
            if let Some(p) = prev_m {
                let f = if bold { &self.font_bold } else { &self.font_reg };
                total += f.horizontal_kern(p, ch, px_size).unwrap_or(0.0);
            }
            total += self.glyph(ch, px_size, bold).metrics.advance_width;
            prev_m = Some(ch);
        }
        let (shown, draw_w) = if total <= max_px {
            (text.to_string(), total)
        } else {
            let ell = self.glyph('…', px_size, bold).metrics.advance_width;
            let mut acc = 0.0f32;
            let mut out = String::new();
            let mut prev_t: Option<char> = None;
            for ch in text.chars() {
                let kern = prev_t
                    .map(|p| (if bold { &self.font_bold } else { &self.font_reg }).horizontal_kern(p, ch, px_size).unwrap_or(0.0))
                    .unwrap_or(0.0);
                let adv = self.glyph(ch, px_size, bold).metrics.advance_width;
                if acc + kern + adv + ell > max_px { break; }
                out.push(ch);
                acc += kern + adv;
                prev_t = Some(ch);
            }
            out.push('…');
            (out, acc + ell)
        };
        let mut pen = match align {
            Align::Left => (x * s).round(),
            Align::Center => (x * s + (max_px - draw_w) * 0.5).round(),
            Align::Right => (x * s + max_px - draw_w).round(),
        };
        let baseline = (cy * s + px_size * 0.34).round();
        let pm_w = pm.width() as i32;
        let pm_h = pm.height() as i32;
        let mut prev: Option<char> = None;
        for ch in shown.chars() {
            if let Some(p) = prev {
                let f = if bold { &self.font_bold } else { &self.font_reg };
                pen += f.horizontal_kern(p, ch, px_size).unwrap_or(0.0);
            }
            let g = self.glyph(ch, px_size, bold);
            let m = g.metrics;
            let gw = m.width as i32;
            let gh = m.height as i32;
            let gx0 = (pen + m.xmin as f32).round() as i32;
            let gy0 = (baseline - (m.ymin + gh) as f32).round() as i32;
            if gw > 0 && gh > 0 {
                let dst = pm.data_mut();
                for by in 0..gh {
                    let ty = gy0 + by;
                    if ty < 0 || ty >= pm_h { continue; }
                    let row = (by * gw) as usize;
                    for bx in 0..gw {
                        let tx = gx0 + bx;
                        if tx < 0 || tx >= pm_w { continue; }
                        let cov = g.bitmap[row + bx as usize];
                        if cov == 0 { continue; }
                        let t = cov as f32 / 255.0;
                        let sa = ((t - 0.06) / 0.80).clamp(0.0, 1.0).powf(0.88);
                        if sa <= 0.002 { continue; }
                        let inv = 1.0 - sa;
                        let di = ((ty * pm_w + tx) * 4) as usize;
                        dst[di] = (col.0 as f32 * sa + dst[di] as f32 * inv).clamp(0.0, 255.0) as u8;
                        dst[di + 1] = (col.1 as f32 * sa + dst[di + 1] as f32 * inv).clamp(0.0, 255.0) as u8;
                        dst[di + 2] = (col.2 as f32 * sa + dst[di + 2] as f32 * inv).clamp(0.0, 255.0) as u8;
                        dst[di + 3] = 255;
                    }
                }
            }
            pen += m.advance_width;
            prev = Some(ch);
        }
    }
}

#[derive(Clone, Copy)]
enum Align { Left, Center, Right }

fn file_ext_chip(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((_, ext)) if !ext.is_empty() => {
            let clean: String = ext.chars().filter(|c| c.is_ascii_alphanumeric()).take(4).collect();
            if clean.is_empty() { "FILE".into() } else { clean.to_ascii_uppercase() }
        }
        _ => "FILE".into(),
    }
}

fn in_rect(pos: Option<(f32, f32)>, x: f32, y: f32, w: f32, h: f32) -> bool {
    pos.is_some_and(|(mx, my)| mx >= x && mx <= x + w && my >= y && my <= y + h)
}

fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 { return None; }
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let k = 0.552_284_8_f32;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r * (1.0 - k), y, x + w, y + r * (1.0 - k), x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r * (1.0 - k), x + w - r * (1.0 - k), y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r * (1.0 - k), y + h, x, y + h - r * (1.0 - k), x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r * (1.0 - k), x + r * (1.0 - k), y, x + r, y);
    pb.close();
    pb.finish()
}

#[cfg(windows)]
mod host {
    use super::*;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint,
        GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        PAINTSTRUCT, SRCCOPY, StretchDIBits,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
    use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
        GWLP_USERDATA, GetClientRect, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, IDC_ARROW,
        IDC_HAND, IsIconic, KillTimer, LoadCursorW, LoadIconW, MSG, PostMessageW, PostQuitMessage,
        RegisterClassExW, SM_CXSCREEN, SM_CYSCREEN, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE,
        SWP_NOZORDER, SetCursor,
        SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
        TranslateMessage, WM_APP, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_DROPFILES,
        WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
        WM_PAINT,
        WM_SETCURSOR, WM_TIMER, WNDCLASSEXW, WS_CAPTION, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
    };
    use windows_sys::w;

    const WM_APP_BG: u32 = WM_APP + 55;
    const TIMER_POLL: usize = 91;

    static OPEN_HWND: AtomicIsize = AtomicIsize::new(0);

    struct WinState {
        hwnd: HWND,
        app: Shared,
        vm: AppVm,
        renderer: AppRenderer,
        hits: Vec<Hit>,
        dpi: f32,
        bgra_buf: Vec<u8>,
        last_hovered_hit: Option<usize>,
        bg_tx: Sender<BgMsg>,
        bg_rx: Receiver<BgMsg>,
        toast_ticks: u8,
        pending_drag: Option<(String, String, f32, f32)>,
    }

    static APP_OPENING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    pub fn open_or_focus(app: Shared) {
        let existing = OPEN_HWND.load(Ordering::SeqCst) as HWND;
        if !existing.is_null() {
            unsafe {
                if IsIconic(existing) != 0 {
                    ShowWindow(existing, SW_RESTORE);
                }
                ShowWindow(existing, SW_SHOW);
                SetForegroundWindow(existing);
            }
            return;
        }
        if APP_OPENING
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        std::thread::spawn(move || {
            run_app_window(app);
            APP_OPENING.store(false, Ordering::SeqCst);
            trim_working_set();
            std::thread::sleep(std::time::Duration::from_millis(350));
            trim_working_set();
        });
    }

    fn run_app_window(app: Shared) {
        let cfg = app.config.lock().unwrap().clone();
        let autostart = cfg.auto_start;
        let guide_step = None;
        let (bg_tx, bg_rx) = mpsc::channel();
        let addresses: Vec<String> = app.addresses.iter().map(|a| a.to_string()).collect();
        let selected_ip = app.preferred.map(|a| a.to_string()).or_else(|| addresses.first().cloned());

        let vm = AppVm {
            tab: NavTab::Island,
            config: cfg,
            autostart,
            memory: memory_metrics(),
            hover: None,
            toast: None,
            update_state: AppUpdateState::Idle,
            latest_release: None,
            pairing_key: None,
            phone_port: app.phone_port.load(Ordering::SeqCst),
            addresses,
            selected_ip,
            direct_ap: crate::shared::current_direct_ap(&app),
            direct_starting: false,
            direct_qr_step: 0,
            fw_public_ok: true,
            qr_side: 0,
            qr_cells: Vec::new(),
            transfer_pane: 0,
            files: Vec::new(),
            notes: Vec::new(),
            note_draft: String::new(),
            note_focused: false,
            scroll_y: 0.0,
            guide_step,
        };

        let mut st = Box::new(WinState {
            hwnd: std::ptr::null_mut(),
            app,
            vm,
            renderer: AppRenderer::new(),
            hits: Vec::with_capacity(64),
            dpi: 1.0,
            bgra_buf: Vec::new(),
            last_hovered_hit: None,
            bg_tx,
            bg_rx,
            toast_ticks: 0,
            pending_drag: None,
        });
        st.sync_state();

        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let cls = w!("LunareNativeDesktopAppClass");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(app_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: LoadIconW(hinst, 1 as *const u16),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: cls,
                hIconSm: LoadIconW(hinst, 1 as *const u16),
            };
            RegisterClassExW(&wc);

            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let mut rc = RECT { left: 0, top: 0, right: APP_W as i32, bottom: APP_H as i32 };
            AdjustWindowRectEx(&mut rc, style, 0, 0);
            let win_w = rc.right - rc.left;
            let win_h = rc.bottom - rc.top;
            let sx = (GetSystemMetrics(SM_CXSCREEN) - win_w) / 2;
            let sy = (GetSystemMetrics(SM_CYSCREEN) - win_h) / 2;

            let hwnd = CreateWindowExW(
                0,
                cls,
                w!("Luna Land"),
                style,
                sx.max(20),
                sy.max(20),
                win_w,
                win_h,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return;
            }
            let dpi = GetDpiForWindow(hwnd);
            if dpi > 0 {
                let mut eff_dpi = (dpi as f32 / 96.0).clamp(0.75, 4.0);
                let mut work = RECT {
                    left: 0,
                    top: 0,
                    right: GetSystemMetrics(SM_CXSCREEN),
                    bottom: GetSystemMetrics(SM_CYSCREEN),
                };
                let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                if !hmon.is_null() {
                    let mut mi: MONITORINFO = std::mem::zeroed();
                    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                    if GetMonitorInfoW(hmon, &mut mi) != 0 {
                        work = mi.rcWork;
                    }
                }
                let mut chrome = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                AdjustWindowRectEx(&mut chrome, style, 0, 0);
                let chrome_w = (chrome.right - chrome.left).max(0) as f32;
                let chrome_h = (chrome.bottom - chrome.top).max(0) as f32;
                let max_w = ((work.right - work.left) as f32 - chrome_w - 16.0).max(320.0);
                let max_h = ((work.bottom - work.top) as f32 - chrome_h - 16.0).max(240.0);
                eff_dpi = eff_dpi.min(max_w / APP_W).min(max_h / APP_H).max(0.75);
                st.dpi = eff_dpi;
                let mut rc2 = RECT {
                    left: 0,
                    top: 0,
                    right: (APP_W * st.dpi).round() as i32,
                    bottom: (APP_H * st.dpi).round() as i32,
                };
                AdjustWindowRectEx(&mut rc2, style, 0, 0);
                let rw = rc2.right - rc2.left;
                let rh = rc2.bottom - rc2.top;
                let cx = work.left + ((work.right - work.left) - rw) / 2;
                let cy = work.top + ((work.bottom - work.top) - rh) / 2;
                SetWindowPos(hwnd, std::ptr::null_mut(), cx.max(work.left + 8), cy.max(work.top + 8), rw, rh, 0);
            }
            st.hwnd = hwnd;
            OPEN_HWND.store(hwnd as isize, Ordering::SeqCst);
            let ptr = Box::into_raw(st);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
            DragAcceptFiles(hwnd, 1);
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            SetTimer(hwnd, TIMER_POLL, 1500, None);

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            OPEN_HWND.store(0, Ordering::SeqCst);
            let _ = Box::from_raw(ptr);
        }
    }

    impl WinState {
        fn sync_state(&mut self) {
            self.vm.memory = memory_metrics();
            self.vm.config = self.app.config.lock().unwrap().clone();
            self.vm.autostart = self.vm.config.auto_start;
            let next_port = self.app.phone_port.load(Ordering::SeqCst);
            let port_changed = self.vm.phone_port != next_port;
            self.vm.phone_port = next_port;

            if !matches!(self.vm.update_state, AppUpdateState::Checking | AppUpdateState::Downloading(_)) {
                if let Some(info) = self.app.last_update.lock().unwrap().clone() {
                    if info.update_available {
                        self.vm.latest_release = Some(info.clone());
                        self.vm.update_state = AppUpdateState::Available(info);
                    } else if matches!(self.vm.update_state, AppUpdateState::Idle) {
                        self.vm.update_state = AppUpdateState::UpToDate;
                    }
                }
            }

            let lib = self.app.library.lock().unwrap();
            let direct = crate::shared::current_direct_ap(&self.app);
            let direct_changed = self.vm.direct_ap.as_ref().map(|d| &d.ssid) != direct.as_ref().map(|d| &d.ssid);
            let pair_changed = self.vm.pairing_key != lib.pairing || port_changed || direct_changed;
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
            self.vm.files = lib
                .files
                .iter()
                .rev()
                .map(|f| {
                    let shared = lib.pairing.is_some() && f.shared_with == lib.pairing;
                    (f.id.to_string(), f.name.clone(), f.bytes, f.incoming, shared)
                })
                .collect();
            self.vm.notes = lib.notes.iter().map(|n| (n.id.to_string(), n.incoming, n.text.clone())).collect();
            drop(lib);
            if pair_changed || (self.vm.pairing_key.is_some() && self.vm.qr_side == 0) {
                self.rebuild_qr();
            }
        }

        fn rebuild_qr(&mut self) {
            let port = self.app.phone_port.load(Ordering::SeqCst);
            let payload = if let Some(ref ap) = self.vm.direct_ap {
                if self.vm.direct_qr_step == 0 {
                    Some(ap.wifi_qr_payload())
                } else {
                    self.vm.pairing_key.as_ref().map(|key| format!("http://{}:{port}/{key}/", ap.ip))
                }
            } else if let (Some(key), Some(ip)) = (&self.vm.pairing_key, &self.vm.selected_ip) {
                (port > 0).then(|| format!("http://{ip}:{port}/{key}/"))
            } else {
                None
            };
            if let Some(data) = payload {
                if let Ok(code) = QrCode::new(data.as_bytes()) {
                    self.vm.qr_side = code.width();
                    self.vm.qr_cells = code
                        .to_colors()
                        .iter()
                        .map(|&c| c == qrcode::Color::Dark)
                        .collect();
                    return;
                }
            }
            self.vm.qr_side = 0;
            self.vm.qr_cells.clear();
        }

        fn toast(&mut self, msg: impl Into<String>) {
            self.vm.toast = Some(msg.into());
            self.toast_ticks = 3;
        }

        fn save_cfg(&mut self) {
            // Preserve Island-managed AI & pairing secrets so toggling Desktop App settings never wipes them
            {
                let mut guard = self.app.config.lock().unwrap_or_else(|e| e.into_inner());
                if self.vm.config.ai_api_key.is_empty() && !guard.ai_api_key.is_empty() {
                    self.vm.config.ai_api_key = guard.ai_api_key.clone();
                }
                if !guard.ai_provider.is_empty() {
                    self.vm.config.ai_provider = guard.ai_provider.clone();
                }
                if !guard.ai_model.is_empty() {
                    self.vm.config.ai_model = guard.ai_model.clone();
                }
                *guard = self.vm.config.clone();
            }
            let _ = self.vm.config.save(&self.app.directory);
        }

        fn handle_action(&mut self, act: AppAction) {
            let en = self.vm.config.is_en();
            match act {
                AppAction::Nav(t) => {
                    self.vm.guide_step = None;
                    self.vm.tab = t;
                    self.vm.scroll_y = 0.0;
                    self.vm.note_focused = false;
                    if matches!(t, NavTab::Transfer) {
                        self.vm.fw_public_ok = crate::win_system::is_public_firewall_allowed();
                    }
                    self.sync_state();
                }
                AppAction::OpenGuide => {
                    self.vm.guide_step = Some(0);
                    self.vm.note_focused = false;
                }
                AppAction::GuideStep(step) => {
                    self.vm.guide_step = Some(step.min(3));
                }
                AppAction::FinishGuide => {
                    self.vm.guide_step = None;
                    self.vm.config.onboarded = true;
                    self.save_cfg();
                    crate::island_win::toggle_island_from_app();
                }
                AppAction::SetLang(is_en) => {
                    self.vm.config.language = if is_en { "en".into() } else { "id".into() };
                    self.save_cfg();
                }
                AppAction::SetShape(notch) => {
                    self.vm.config.notch_mode = notch;
                    self.save_cfg();
                }
                AppAction::SetGlassTheme(theme) => {
                    self.vm.config.glass_theme = crate::state::normalize_glass_theme(theme).into();
                    self.save_cfg();
                }
                AppAction::ToggleIslandPreview => crate::island_win::toggle_island_from_app(),
                AppAction::ToggleAutoLyrics => {
                    self.vm.config.auto_lyrics = !self.vm.config.auto_lyrics;
                    self.save_cfg();
                }
                AppAction::ToggleLyricsTranslate => {
                    self.vm.config.lyrics_translate = !self.vm.config.lyrics_translate;
                    self.save_cfg();
                }
                AppAction::ToggleLyricKaraoke => {
                    self.vm.config.lyric_karaoke = !self.vm.config.lyric_karaoke;
                    self.save_cfg();
                }
                AppAction::ToggleClockIdle => {
                    self.vm.config.show_clock_idle = !self.vm.config.show_clock_idle;
                    self.save_cfg();
                }
                AppAction::ToggleClockDate => {
                    self.vm.config.clock_show_date = !self.vm.config.clock_show_date;
                    if self.vm.config.clock_show_date {
                        self.vm.config.show_clock_idle = true;
                    }
                    self.save_cfg();
                }
                AppAction::ToggleDownloadsPill => {
                    self.vm.config.show_downloads_pill = !self.vm.config.show_downloads_pill;
                    self.save_cfg();
                }
                AppAction::ToggleMirrorPcNotifs => {
                    self.vm.config.mirror_pc_notifications = !self.vm.config.mirror_pc_notifications;
                    self.save_cfg();
                }
                AppAction::ToggleAutoPeek => {
                    self.vm.config.auto_peek = !self.vm.config.auto_peek;
                    self.save_cfg();
                }
                AppAction::ToggleFullscreenHide => {
                    self.vm.config.fullscreen_auto_hide = !self.vm.config.fullscreen_auto_hide;
                    self.save_cfg();
                }
                AppAction::ToggleHudOsd => {
                    self.vm.config.hud_osd = !self.vm.config.hud_osd;
                    self.save_cfg();
                }
                AppAction::CopyMcpConfig => {
                    clipboard_set_text(&crate::agent_bridge::mcp_config_snippet());
                    self.toast(if en {
                        "MCP config copied to clipboard."
                    } else {
                        "Config MCP disalin ke clipboard."
                    });
                }
                AppAction::ToggleSilent => {
                    self.vm.config.silent = !self.vm.config.silent;
                    self.save_cfg();
                }
                AppAction::SetFocusMin(m) => {
                    self.vm.config.focus_minutes = m;
                    self.save_cfg();
                }
                AppAction::CycleMonitorMode => {
                    let count = crate::win_system::enumerate_monitors().len().max(1);
                    let mut opts: Vec<String> = vec!["primary".into()];
                    for idx in 1..=count {
                        opts.push(idx.to_string());
                    }
                    opts.push("cursor".into());
                    let cur = opts
                        .iter()
                        .position(|m| m == &self.vm.config.monitor_mode)
                        .unwrap_or(0);
                    self.vm.config.monitor_mode = opts[(cur + 1) % opts.len()].clone();
                    self.save_cfg();
                }
                AppAction::ToggleAutostart => {
                    let next = !self.vm.config.auto_start;
                    if set_autostart_enabled(next) {
                        self.vm.config.auto_start = next;
                        self.vm.autostart = next;
                        self.save_cfg();
                    }
                }
                AppAction::StartDirectOffline => {
                    if self.vm.direct_starting { return; }
                    self.vm.direct_starting = true;
                    let app_clone = self.app.clone();
                    let tx = self.bg_tx.clone();
                    let hwnd_raw = self.hwnd as usize;
                    std::thread::spawn(move || {
                        let res = crate::shared::start_direct_offline(&app_clone);
                        let _ = tx.send(BgMsg::DirectApReady(res));
                        unsafe { PostMessageW(hwnd_raw as HWND, WM_APP_BG, 0, 0) };
                    });
                }
                AppAction::AllowFirewall => {
                    let ok = crate::win_system::request_public_firewall_allow();
                    if ok {
                        std::thread::sleep(std::time::Duration::from_millis(450));
                        self.vm.fw_public_ok = crate::win_system::is_public_firewall_allowed();
                        self.toast(if en { "Firewall access granted for offline transfer." } else { "Akses Firewall dibuka untuk transfer offline." });
                    }
                }
                AppAction::ToggleSameWifi => {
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
                            self.toast(if en { "No Wi-Fi found — use Direct Offline." } else { "Tidak ada Wi-Fi — pakai Direct Offline." });
                        } else {
                            crate::shared::activate_saved_pairing(&self.app);
                            self.vm.fw_public_ok = crate::win_system::is_public_firewall_allowed();
                        }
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
                    self.sync_state();
                }
                AppAction::ResetQrSession => {
                    let restarted_direct = crate::shared::reset_saved_pairing_session(&self.app);
                    if restarted_direct {
                        self.vm.direct_ap = crate::shared::current_direct_ap(&self.app);
                        self.vm.direct_qr_step = 0;
                    }
                    self.sync_state();
                    self.rebuild_qr();
                    self.toast(if en { "QR code reset — scan new QR on phone." } else { "QR baru dibuat — scan ulang dari HP." });
                }
                AppAction::SetDirectQrStep(step) => {
                    self.vm.direct_qr_step = step;
                    self.rebuild_qr();
                }
                AppAction::CycleIp => {
                    if self.vm.addresses.len() >= 2 {
                        let cur = self.vm.selected_ip.as_deref().unwrap_or("");
                        let idx = self.vm.addresses.iter().position(|a| a == cur).unwrap_or(0);
                        self.vm.selected_ip = Some(self.vm.addresses[(idx + 1) % self.vm.addresses.len()].clone());
                        self.rebuild_qr();
                    }
                }
                AppAction::CopyLinkOrPass => {
                    let port = self.app.phone_port.load(Ordering::SeqCst);
                    let active_ip = self
                        .vm
                        .direct_ap
                        .as_ref()
                        .map(|ap| ap.ip.as_str())
                        .or(self.vm.selected_ip.as_deref());
                    if let (Some(key), Some(ip)) = (&self.vm.pairing_key, active_ip) {
                        clipboard_set_text(&format!("http://{ip}:{port}/{key}/"));
                        self.toast(if en { "Session link copied." } else { "Tautan sesi disalin." });
                    }
                }
                AppAction::SetTransferPane(p) => {
                    self.vm.transfer_pane = p;
                    self.vm.scroll_y = 0.0;
                    if p == 0 { self.vm.note_focused = false; }
                }
                AppAction::PickFiles => {
                    let picked = pick_open_files(self.hwnd, if en { "Select files" } else { "Pilih file" }, &[("All Files", "*.*")], true);
                    let share = self.vm.pairing_key.is_some();
                    let mut count = 0;
                    for p in picked {
                        if p.is_file() && add_local_file(&self.app, &p, share).is_ok() { count += 1; }
                    }
                    if count > 0 {
                        self.sync_state();
                        self.toast(if en { format!("{count} file(s) added.") } else { format!("{count} file ditambahkan.") });
                    }
                }
                AppAction::OpenFile(id, name) => {
                    match materialize_named_file(&self.app.directory, &id, &name) {
                        Ok(path) => {
                            if !shell_open(&path.to_string_lossy()) {
                                self.toast(if en { "Unable to open file." } else { "Gagal membuka file." });
                            }
                        }
                        Err(_) => self.toast(if en { "File not found." } else { "File tidak ditemukan." }),
                    }
                }
                AppAction::CopyFile(id, name) => {
                    match materialize_named_file(&self.app.directory, &id, &name) {
                        Ok(path) => {
                            if clipboard_set_files(&[path]) {
                                self.toast(if en { "File copied — press Ctrl+V to paste." } else { "File disalin — tekan Ctrl+V untuk tempel." });
                            }
                        }
                        Err(_) => self.toast(if en { "File not found." } else { "File tidak ditemukan." }),
                    }
                }
                AppAction::ShareFile(id) => {
                    {
                        let mut lib = self.app.library.lock().unwrap();
                        if let Some(key) = lib.pairing.clone() {
                            if let Some(f) = lib.files.iter_mut().find(|f| f.id.to_string() == id) {
                                f.shared_with = Some(key);
                                let _ = persist_library(&self.app.directory, &lib.files);
                            }
                        }
                    }
                    self.sync_state();
                }
                AppAction::SaveFile(id, name) => {
                    if let Some(dest) = pick_save_file(self.hwnd, if en { "Save file" } else { "Simpan file" }, &name, &[("All Files", "*.*")]) {
                        let src = self.app.directory.join("files").join(&id);
                        if std::fs::copy(src, dest).is_ok() {
                            self.toast(if en { "File saved." } else { "File tersimpan." });
                        }
                    }
                }
                AppAction::DeleteFile(id) => {
                    {
                        let mut lib = self.app.library.lock().unwrap();
                        lib.files.retain(|f| f.id.to_string() != id);
                        let _ = persist_library(&self.app.directory, &lib.files);
                        remove_stored_file(&self.app.directory, &id);
                    }
                    self.sync_state();
                }
                AppAction::FocusNoteInput => {
                    self.vm.note_focused = true;
                }
                AppAction::SendNote => {
                    let txt = self.vm.note_draft.trim().to_string();
                    if txt.is_empty() { return; }
                    {
                        let mut lib = self.app.library.lock().unwrap();
                        if lib.notes.len() >= 30 { lib.notes.remove(0); }
                        lib.notes.push(Note::new(false, txt));
                        let _ = persist_notes(&self.app.directory, &lib.notes);
                    }
                    self.vm.note_draft.clear();
                    self.sync_state();
                }
                AppAction::DeleteNote(id) => {
                    if let Ok(uuid) = uuid::Uuid::parse_str(&id) {
                        if crate::shared::delete_note_by_id(&self.app, uuid) {
                            self.sync_state();
                            self.toast(if en { "Message deleted." } else { "Pesan dihapus." });
                        }
                    }
                }
                AppAction::ClearNotes => {
                    crate::shared::clear_all_notes(&self.app);
                    self.sync_state();
                    self.toast(if en { "Messages cleared." } else { "Semua pesan dihapus." });
                }
                AppAction::CopyText(s) => {
                    clipboard_set_text(&s);
                    self.toast(if en { "Copied." } else { "Disalin." });
                }
                AppAction::OpenPictures => {
                    if let Some(p) = std::env::var_os("USERPROFILE") {
                        let dir = PathBuf::from(p).join("Pictures").join("Lunare");
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = shell_open(&dir.to_string_lossy());
                    }
                }
                AppAction::CheckUpdate => {
                    if matches!(self.vm.update_state, AppUpdateState::Checking | AppUpdateState::Downloading(_)) {
                        return;
                    }
                    self.vm.update_state = AppUpdateState::Checking;
                    let repo = self.vm.config.update_repo.clone();
                    let tx = self.bg_tx.clone();
                    let hwnd_raw = self.hwnd as usize;
                    std::thread::spawn(move || {
                        let res = check_latest_release(&repo);
                        let _ = tx.send(BgMsg::Checked(res));
                        unsafe { PostMessageW(hwnd_raw as HWND, WM_APP_BG, 0, 0) };
                    });
                }
                AppAction::InstallUpdate => {
                    if matches!(self.vm.update_state, AppUpdateState::Downloading(_)) {
                        return;
                    }
                    let Some(info) = self.vm.latest_release.clone() else { return };
                    let Some(url) = info.asset_url else {
                        let _ = shell_open(&info.release_url);
                        return;
                    };
                    let name = info.asset_name.unwrap_or_else(|| "Luna-Land-x64.exe".into());
                    self.vm.update_state = AppUpdateState::Downloading(0);
                    let tx = self.bg_tx.clone();
                    let dir = self.app.directory.clone();
                    let hwnd_raw = self.hwnd as usize;
                    std::thread::spawn(move || {
                        let tx_p = tx.clone();
                        let res = download_and_install_update(&url, &name, &dir, move |pct| {
                            let _ = tx_p.send(BgMsg::Progress(pct));
                            unsafe { PostMessageW(hwnd_raw as HWND, WM_APP_BG, 0, 0) };
                        });
                        let _ = tx.send(BgMsg::Finished(res));
                        unsafe { PostMessageW(hwnd_raw as HWND, WM_APP_BG, 0, 0) };
                    });
                }
                AppAction::OpenReleaseUrl => {
                    if let Some(info) = &self.vm.latest_release {
                        let _ = shell_open(&info.release_url);
                    }
                }
                AppAction::OpenGithubUrl => {
                    let _ = shell_open("https://github.com/fibzzyy/luna-land");
                }
                AppAction::OpenGithubIssuesUrl => {
                    let _ = shell_open("https://github.com/fibzzyy/luna-land/issues");
                }
                AppAction::OpenSupportUrl => {
                    let _ = shell_open("https://sociabuzz.com/aezrayt/tribe");
                }
                AppAction::ImportJson => {
                    let picked = pick_open_files(self.hwnd, "Import Luna Land JSON", &[("JSON (*.json)", "*.json")], false);
                    if let Some(p) = picked.first() {
                        if let Ok(raw) = std::fs::read_to_string(p) {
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
                                self.save_cfg();
                                self.toast(if en { "Backup restored." } else { "Cadangan diterapkan." });
                            }
                        }
                    }
                }
                AppAction::ExportJson => {
                    if let Some(dest) = pick_save_file(self.hwnd, "Export Luna Land JSON", "LunaLand.json", &[("JSON (*.json)", "*.json")]) {
                        let safe_cfg = self.vm.config.export_sanitized();
                        if let Ok(bytes) = serde_json::to_vec_pretty(&safe_cfg) {
                            if std::fs::write(dest, bytes).is_ok() {
                                self.toast(if en { "Backup exported." } else { "Cadangan tersimpan." });
                            }
                        }
                    }
                }
                AppAction::QuitAll => {
                    crate::island_win::quit_island_from_app();
                    unsafe { DestroyWindow(self.hwnd) };
                    return;
                }
            }
            unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
        }
    }

    unsafe extern "system" fn app_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut WinState;
        if ptr.is_null() {
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        let st = unsafe { &mut *ptr };

        match msg {
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                unsafe {
                    let mut ps: PAINTSTRUCT = std::mem::zeroed();
                    let hdc = BeginPaint(hwnd, &mut ps);
                    let mut rc: RECT = std::mem::zeroed();
                    GetClientRect(hwnd, &mut rc);
                    let px_w = (rc.right - rc.left).max(1);
                    let px_h = (rc.bottom - rc.top).max(1);
                    let pm = st.renderer.render(&st.vm, px_w as f32 / st.dpi, px_h as f32 / st.dpi, st.dpi, &mut st.hits);

                    let src = pm.data();
                    st.bgra_buf.resize(src.len(), 0);
                    for (d, s_px) in st.bgra_buf.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                        d[0] = s_px[2];
                        d[1] = s_px[1];
                        d[2] = s_px[0];
                        d[3] = 255;
                    }
                    let bmi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: pm.width() as i32,
                            biHeight: -(pm.height() as i32),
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
                    StretchDIBits(hdc, 0, 0, px_w, px_h, 0, 0, pm.width() as i32, pm.height() as i32, st.bgra_buf.as_ptr() as *const _, &bmi, DIB_RGB_COLORS, SRCCOPY);
                    EndPaint(hwnd, &ps);
                }
                return 0;
            }
            WM_SETCURSOR => {
                let hand = st.vm.hover.is_some_and(|(mx, my)| {
                    st.hits.iter().any(|h| mx >= h.x && mx <= h.x + h.w && my >= h.y && my <= h.y + h.h)
                });
                unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), if hand { IDC_HAND } else { IDC_ARROW })) };
                return 1;
            }
            WM_MOUSEMOVE => {
                let lx = ((lparam & 0xFFFF) as i16 as f32) / st.dpi;
                let ly = (((lparam >> 16) & 0xFFFF) as i16 as f32) / st.dpi;
                if let Some((ref id, ref name, sx, sy)) = st.pending_drag {
                    if (wparam & 0x0001) == 0 {
                        st.pending_drag = None;
                    } else if (lx - sx).hypot(ly - sy) >= 6.0 {
                        let (drag_id, drag_name) = (id.clone(), name.clone());
                        st.pending_drag = None;
                        if let Ok(path) = materialize_named_file(&st.app.directory, &drag_id, &drag_name) {
                            let _ = start_file_drag_out(hwnd, &path);
                        }
                        return 0;
                    }
                }
                st.vm.hover = Some((lx, ly));
                let cur_hit = st
                    .hits
                    .iter()
                    .rposition(|h| lx >= h.x && lx <= h.x + h.w && ly >= h.y && ly <= h.y + h.h);
                if cur_hit != st.last_hovered_hit {
                    st.last_hovered_hit = cur_hit;
                    unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
                }
                return 0;
            }
            WM_LBUTTONDOWN => {
                let lx = ((lparam & 0xFFFF) as i16 as f32) / st.dpi;
                let ly = (((lparam >> 16) & 0xFFFF) as i16 as f32) / st.dpi;
                st.pending_drag = None;
                if let Some(hit) = st
                    .hits
                    .iter()
                    .rev()
                    .find(|h| lx >= h.x && lx <= h.x + h.w && ly >= h.y && ly <= h.y + h.h)
                {
                    if let AppAction::OpenFile(ref id, ref name) = hit.action {
                        st.pending_drag = Some((id.clone(), name.clone(), lx, ly));
                    }
                }
                return 0;
            }
            WM_LBUTTONUP => {
                st.pending_drag = None;
                let lx = ((lparam & 0xFFFF) as i16 as f32) / st.dpi;
                let ly = (((lparam >> 16) & 0xFFFF) as i16 as f32) / st.dpi;
                if let Some(hit) = st.hits.iter().rev().find(|h| lx >= h.x && lx <= h.x + h.w && ly >= h.y && ly <= h.y + h.h).cloned() {
                    if !matches!(hit.action, AppAction::FocusNoteInput | AppAction::SendNote) {
                        st.vm.note_focused = false;
                    }
                    st.handle_action(hit.action);
                } else if st.vm.note_focused {
                    st.vm.note_focused = false;
                    unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
                }
                return 0;
            }
            WM_KEYDOWN => {
                let vk = wparam as u32;
                if st.vm.note_focused {
                    if vk == 0x0D {
                        st.handle_action(AppAction::SendNote);
                        return 0;
                    }
                    if vk == 0x1B {
                        st.vm.note_focused = false;
                        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
                        return 0;
                    }
                    if vk == 0x56 {
                        let ctrl = unsafe { (GetKeyState(0x11) as u16 & 0x8000) != 0 };
                        if ctrl {
                            if let Some(clip) = clipboard_get_text() {
                                for ch in clip.chars().take(500) {
                                    if !ch.is_control() && st.vm.note_draft.len() < 4000 {
                                        st.vm.note_draft.push(ch);
                                    }
                                }
                                unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
                            }
                            return 0;
                        }
                    }
                }
                return 0;
            }
            WM_CHAR => {
                if st.vm.note_focused {
                    let code = wparam as u32;
                    if code == 8 {
                        st.vm.note_draft.pop();
                        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
                    } else if let Some(ch) = char::from_u32(code) {
                        if !ch.is_control() && st.vm.note_draft.len() < 4000 {
                            st.vm.note_draft.push(ch);
                            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
                        }
                    }
                }
                return 0;
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam >> 16) as i16) as i32;
                st.vm.scroll_y = (st.vm.scroll_y - (delta as f32 / 120.0) * 38.0).clamp(0.0, 900.0);
                unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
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
                let share = st.vm.pairing_key.is_some();
                let mut ok = 0;
                for p in paths {
                    if p.is_file() && add_local_file(&st.app, &p, share).is_ok() { ok += 1; }
                }
                if ok > 0 {
                    st.vm.guide_step = None;
                    st.vm.tab = NavTab::Transfer;
                    st.vm.transfer_pane = 0;
                    st.sync_state();
                    st.toast(format!("{ok} file(s) added."));
                    unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
                }
                return 0;
            }
            WM_TIMER if wparam == TIMER_POLL => {
                if st.toast_ticks > 0 {
                    st.toast_ticks -= 1;
                    if st.toast_ticks == 0 { st.vm.toast = None; }
                }
                st.sync_state();
                unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
                return 0;
            }
            WM_APP_BG => {
                while let Ok(ev) = st.bg_rx.try_recv() {
                    match ev {
                        BgMsg::Checked(res) => match res {
                            Ok(info) => {
                                *st.app.last_update.lock().unwrap() = Some(info.clone());
                                if info.update_available {
                                    st.vm.latest_release = Some(info.clone());
                                    st.vm.update_state = AppUpdateState::Available(info);
                                } else {
                                    st.vm.update_state = AppUpdateState::UpToDate;
                                }
                            }
                            Err(e) => st.vm.update_state = AppUpdateState::Error(e),
                        },
                        BgMsg::Progress(pct) => st.vm.update_state = AppUpdateState::Downloading(pct),
                        BgMsg::Finished(res) => match res {
                            Ok(_) => {
                                crate::island_win::quit_island_from_app();
                                unsafe { DestroyWindow(hwnd) };
                                return 0;
                            }
                            Err(e) => st.vm.update_state = AppUpdateState::Error(e),
                        },
                        BgMsg::DirectApReady(res) => {
                            st.vm.direct_starting = false;
                            match res {
                                Ok(info) => {
                                    st.vm.selected_ip = Some(info.ip.clone());
                                    st.vm.direct_ap = Some(info);
                                    st.vm.direct_qr_step = 0;
                                    st.vm.fw_public_ok = crate::win_system::is_public_firewall_allowed();
                                    st.sync_state();
                                    st.rebuild_qr();
                                    let en = st.vm.config.is_en();
                                    st.toast(if en {
                                        "Direct Offline ready — scan 1. Wi-Fi first."
                                    } else {
                                        "Direct Offline aktif — scan 1. Wi-Fi dulu."
                                    });
                                }
                                Err(e) => st.toast(e),
                            }
                        }
                    }
                }
                unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
                return 0;
            }
            WM_DPICHANGED => {
                let d = (wparam & 0xFFFF) as f32;
                if d >= 72.0 {
                    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
                    let mut eff_dpi = (d / 96.0).clamp(0.75, 4.0);
                    unsafe {
                        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                        if !hmon.is_null() {
                            let mut mi: MONITORINFO = std::mem::zeroed();
                            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                            if GetMonitorInfoW(hmon, &mut mi) != 0 {
                                let work = mi.rcWork;
                                let mut chrome = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                                AdjustWindowRectEx(&mut chrome, style, 0, 0);
                                let cw = (chrome.right - chrome.left).max(0) as f32;
                                let ch = (chrome.bottom - chrome.top).max(0) as f32;
                                let max_w = ((work.right - work.left) as f32 - cw - 16.0).max(320.0);
                                let max_h = ((work.bottom - work.top) as f32 - ch - 16.0).max(240.0);
                                eff_dpi = eff_dpi.min(max_w / APP_W).min(max_h / APP_H).max(0.75);
                            }
                        }
                        st.dpi = eff_dpi;
                        let mut rc2 = RECT {
                            left: 0,
                            top: 0,
                            right: (APP_W * st.dpi).round() as i32,
                            bottom: (APP_H * st.dpi).round() as i32,
                        };
                        AdjustWindowRectEx(&mut rc2, style, 0, 0);
                        let rw = rc2.right - rc2.left;
                        let rh = rc2.bottom - rc2.top;
                        let (nx, ny) = if lparam != 0 {
                            let sug = &*(lparam as *const RECT);
                            (sug.left, sug.top)
                        } else {
                            (20, 20)
                        };
                        SetWindowPos(hwnd, std::ptr::null_mut(), nx, ny, rw, rh, SWP_NOZORDER | SWP_NOACTIVATE);
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                }
                return 0;
            }
            WM_CLOSE => {
                unsafe {
                    KillTimer(hwnd, TIMER_POLL);
                    DestroyWindow(hwnd);
                }
                return 0;
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                return 0;
            }
            _ => {}
        }
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

#[cfg(windows)]
pub use host::open_or_focus;

#[cfg(not(windows))]
pub fn open_or_focus(_app: Shared) {}

pub fn render_app_previews(out_dir: &std::path::Path) -> std::io::Result<()> {
    let mut renderer = AppRenderer::new();
    let mut hits = Vec::new();
    let cfg = UiConfig::default();
    let mut vm = AppVm {
        tab: NavTab::Island,
        config: cfg,
        autostart: true,
        memory: MemoryMetrics { private_bytes: 4_800_000, working_set_bytes: 900_000, private_mb: 4.8, working_set_mb: 0.9 },
        hover: None,
        toast: None,
        update_state: AppUpdateState::Idle,
        latest_release: None,
        pairing_key: Some("abc123".into()),
        phone_port: 51820,
        addresses: vec!["192.168.137.1".into()],
        selected_ip: Some("192.168.137.1".into()),
        direct_ap: Some(DirectApInfo { ssid: "DIRECT-LL-LunaLand-8F2A".into(), password: "Luna492018".into(), ip: "192.168.137.1".into() }),
        direct_starting: false,
        direct_qr_step: 0,
        fw_public_ok: true,
        qr_side: 0,
        qr_cells: Vec::new(),
        transfer_pane: 1,
        files: vec![
            ("1".into(), "IMG_4821_very_long_filename_example_2026.HEIC".into(), 4_120_000, true, false),
            ("2".into(), "Proposal-LunaLand-Final-v2.pdf".into(), 1_840_000, false, true),
        ],
        notes: vec![
            ("n1".into(), true, "Halo dari iPhone!".into()),
            ("n2".into(), false, "Masuk bro, lanjut kirim file.".into()),
            ("n3".into(), true, "https://fib.web.id/lunaland".into()),
        ],
        note_draft: String::new(),
        note_focused: false,
        scroll_y: 0.0,
        guide_step: None,
    };
    if let Some(ref ap) = vm.direct_ap {
        if let Ok(code) = QrCode::new(ap.wifi_qr_payload().as_bytes()) {
            vm.qr_side = code.width();
            vm.qr_cells = code.to_colors().iter().map(|&c| c == qrcode::Color::Dark).collect();
        }
    }

    let pm1 = renderer.render(&vm, APP_W, APP_H, 1.5, &mut hits);
    image::save_buffer(out_dir.join("07-native-app-overview.png"), pm1.data(), pm1.width(), pm1.height(), image::ColorType::Rgba8)
        .map_err(std::io::Error::other)?;

    vm.tab = NavTab::Transfer;
    let pm2 = renderer.render(&vm, APP_W, APP_H, 1.5, &mut hits);
    image::save_buffer(out_dir.join("08-native-app-settings.png"), pm2.data(), pm2.width(), pm2.height(), image::ColorType::Rgba8)
        .map_err(std::io::Error::other)?;

    vm.tab = NavTab::Agent;
    let pm4 = renderer.render(&vm, APP_W, APP_H, 1.5, &mut hits);
    image::save_buffer(out_dir.join("10-native-app-agent.png"), pm4.data(), pm4.width(), pm4.height(), image::ColorType::Rgba8)
        .map_err(std::io::Error::other)?;

    vm.guide_step = Some(0);
    let pm3 = renderer.render(&vm, APP_W, APP_H, 1.5, &mut hits);
    image::save_buffer(out_dir.join("09-native-app-tutorial.png"), pm3.data(), pm3.width(), pm3.height(), image::ColorType::Rgba8)
        .map_err(std::io::Error::other)?;

    Ok(())
}
