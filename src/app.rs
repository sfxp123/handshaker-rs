use crate::adb::{self, MediaKind, Runtime};
use crate::mirror::{self, ControlCmd, MirrorConfig, MirrorEvent, MirrorSession};
use crate::model::*;
use crate::selection::MarqueeDrag;
use crate::thumbs::{key_for, IconBank, ThumbManager};
use crate::views::{self, ACCENT, ACCENT_BG, ACCENT_TEXT, BG_MAIN, BG_SIDEBAR, BG_TITLE, BORDER, TEXT_MAIN, TEXT_SUB};
use crossbeam_channel::{unbounded, Receiver, Sender};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, TextureOptions, Vec2, ViewportCommand};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MirrorState {
    Stopped,
    Starting,
    Running,
}

pub(crate) enum MediaMsg {
    Images(u64, Result<Vec<RemoteFile>, String>),
    Videos(u64, Result<Vec<RemoteFile>, String>),
    Audio(u64, Result<Vec<RemoteFile>, String>),
    Apps(u64, Result<Vec<AppEntry>, String>),
}

pub(crate) enum OpMsg {
    ConnectResult(String, Result<String, String>),
    Summary(u64, PhoneSummary),
    DirLoaded(u64, u64, String, Result<Vec<RemoteFile>, String>),
    PreviewLoaded(u64, String, Result<(usize, usize, Vec<u8>), String>),
    OpenReady(u64, PathBuf),
    MutateDone(u64, String, bool),
    PasteDone(u64, anyhow::Result<(usize, usize)>),
}

pub(crate) struct PreviewState {
    pub paths: Vec<String>,
    pub index: usize,
    pub texture: Option<TextureHandle>,
    pub loading: bool,
    pub path: String,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct FileClipboard {
    pub serial: String,
    pub files: Vec<RemoteFile>,
    pub cut: bool,
}

pub struct VideoPreviewState {
    pub file: RemoteFile,
    pub paths: Vec<String>,
    pub index: usize,
}

pub(crate) enum ConfirmAction {
    DeleteFiles(Vec<RemoteFile>),
    UninstallApp(String),
}

pub(crate) struct ConfirmDialog {
    pub title: String,
    pub body: String,
    pub confirm_label: String,
    pub action: ConfirmAction,
}

pub(crate) enum InputAction {
    NewFolder(String),
    Rename(RemoteFile),
}

pub(crate) struct InputDialog {
    pub title: String,
    pub hint: String,
    pub value: String,
    pub action: InputAction,
}

/// Per-device browsing snapshot so multiple connected phones can be switched instantly
/// without losing each phone's directory, media lists or selection.
#[derive(Clone, Debug)]
pub struct DeviceCache {
    pub summary: PhoneSummary,
    pub photos: Vec<RemoteFile>,
    pub videos: Vec<RemoteFile>,
    pub music: Vec<RemoteFile>,
    pub apps: Vec<AppEntry>,
    pub photos_error: Option<String>,
    pub file_path: String,
    pub file_path_input: String,
    pub file_entries: Vec<RemoteFile>,
    pub selected_files: HashSet<String>,
    pub select_anchor: Option<String>,
    pub category: Category,
    pub photo_tab: usize,
    pub photo_album_filter: Option<String>,
    pub timeline_scale: usize,
    pub timeline_scope: Option<(i32, u32)>,
    pub search_text: String,
    pub video_tab: usize,
    pub music_tab: usize,
    pub music_folder_filter: Option<String>,
}

impl Default for DeviceCache {
    fn default() -> Self {
        Self {
            summary: PhoneSummary::default(),
            photos: Vec::new(),
            videos: Vec::new(),
            music: Vec::new(),
            apps: Vec::new(),
            photos_error: None,
            file_path: "/sdcard".into(),
            file_path_input: "/sdcard".into(),
            file_entries: Vec::new(),
            selected_files: HashSet::new(),
            select_anchor: None,
            category: Category::Home,
            photo_tab: 0,
            photo_album_filter: None,
            timeline_scale: 0,
            timeline_scope: None,
            search_text: String::new(),
            video_tab: 0,
            music_tab: 0,
            music_folder_filter: None,
        }
    }
}

pub struct HandShakerApp {
    pub rt: Runtime,
    pub ctx: egui::Context,
    pub icons: IconBank,
    pub thumbs: ThumbManager,

    pub devices: Vec<DeviceEntry>,
    dev_rx: Receiver<Vec<DeviceEntry>>,
    pub selected_serial: Option<String>,
    pub category: Category,
    pub sidebar_expanded: bool,
    pub wifi_input: String,
    pub status_message: String,
    pub status_until: Option<Instant>,
    pub show_about: bool,
    pub show_help: bool,
    pub show_settings: bool,

    pub device_gen: u64,
    pub summary: PhoneSummary,
    pub summary_loading: bool,

    pub photos: Vec<RemoteFile>,
    pub videos: Vec<RemoteFile>,
    pub music: Vec<RemoteFile>,
    pub apps: Vec<AppEntry>,
    pub loading_photos: bool,
    pub loading_videos: bool,
    pub loading_music: bool,
    pub loading_apps: bool,
    pub photos_error: Option<String>,

    pub photo_tab: usize,
    pub photo_album_filter: Option<String>,
    pub photo_grid: f32,
    pub timeline_scale: usize,
    pub timeline_scope: Option<(i32, u32)>,
    pub timeline_jump_to: Option<f32>,
    pub video_tab: usize,
    pub music_tab: usize,
    pub music_folder_filter: Option<String>,
    pub sort_by: SortBy,
    pub search_text: String,

    pub file_path: String,
    pub file_path_input: String,
    pub file_entries: Vec<RemoteFile>,
    pub file_loading: bool,
    pub file_view_grid: bool,
    pub file_req_id: u64,
    file_req_counter: Arc<AtomicU64>,

    pub selected_files: HashSet<String>,
    pub preview_photo: Option<PreviewState>,

    pub confirm_dialog: Option<ConfirmDialog>,
    pub input_dialog: Option<InputDialog>,

    pub transfer_progress: Option<TransferProgress>,
    pub transfer_tx: Sender<TransferProgress>,
    transfer_rx: Receiver<TransferProgress>,
    pub transfer_cancel: Option<Arc<AtomicBool>>,
    push_done_rx: Receiver<(u64, Vec<String>)>,
    push_done_tx: Sender<(u64, Vec<String>)>,

    media_tx: Sender<MediaMsg>,
    media_rx: Receiver<MediaMsg>,
    op_tx: Sender<OpMsg>,
    op_rx: Receiver<OpMsg>,

    pub mirror: Option<MirrorSession>,
    pub mirror_state: MirrorState,
    pub mirror_has_video: bool,
    pub mirror_tex: Option<TextureHandle>,
    pub mirror_stream_size: (u16, u16),
    pub mirror_frame_size: (usize, usize),
    pub mirror_fps: f32,
    pub mirror_decode_ms: f32,
    pub mirror_device_name: String,
    pub mirror_logs: VecDeque<String>,
    pub mirror_notice: String,
    pub mirror_preset: usize,
    pub mirror_bitrate_mbps: f32,
    pub mirror_audio: bool,
    pub mirror_stay_awake: bool,
    pub mirror_clipboard_sync: bool,
    pub mirror_show_log: bool,
    pub mouse_dragging_mirror: bool,
    last_mirror_click: Option<(Instant, Pos2)>,

    pub clipboard_text: String,
    pub device_clipboard: String,
    pub os_clipboard: Option<arboard::Clipboard>,
    pub last_sent_clipboard: String,

    pub app_selected: Option<String>,
    pub phone_text_input: String,
    pub save_screenshot: bool,
    pub pending_clipboard: Option<String>,
    pub manual_disconnect: bool,
    pub auto_mirror_requested: bool,

    pub select_anchor: Option<String>,
    pub marquee: Option<MarqueeDrag>,
    pub select_all_requested: bool,
    pub device_cache: HashMap<String, DeviceCache>,
    pub device_switcher_open: bool,
    pub switcher_anchor_rect: Rect,
    pub ui_zoom: f32,

    pub file_clipboard: Option<FileClipboard>,
    pub video_view_grid: bool,
    pub music_view_grid: bool,
    pub video_thumbs: crate::vidpreview::VideoThumbManager,
    pub preview_video: Option<VideoPreviewState>,
    pub marquee_cur_scroll: f32,
}

impl HandShakerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, rt: Runtime) -> anyhow::Result<Self> {
        let ctx = cc.egui_ctx.clone();
        Self::setup_fonts(&ctx);
        Self::setup_style(&ctx);

        let icons = IconBank::load(&ctx);
        let thumbs = ThumbManager::new(&ctx, &rt);
        let video_thumbs = crate::vidpreview::VideoThumbManager::new(&ctx, &rt);
        let (dev_tx, dev_rx) = unbounded::<Vec<DeviceEntry>>();
        {
            let rt_poll = rt.clone();
            let cx = ctx.clone();
            std::thread::spawn(move || {
                let mut tick = 0u32;
                loop {
                    if tick % 2 == 0 {
                        for addr in rt_poll.known_wireless() {
                            let _ = rt_poll.connect(&addr);
                        }
                    }
                    tick += 1;
                    let list = rt_poll.devices();
                    if dev_tx.send(list).is_err() {
                        break;
                    }
                    cx.request_repaint_after(Duration::from_secs(1));
                    std::thread::sleep(Duration::from_secs(2));
                }
            });
        }

        let (media_tx, media_rx) = unbounded::<MediaMsg>();
        let (op_tx, op_rx) = unbounded::<OpMsg>();
        let (transfer_tx, transfer_rx) = unbounded::<TransferProgress>();
        let (push_done_tx, push_done_rx) = unbounded::<(u64, Vec<String>)>();

        let saved_wifi = cc
            .storage
            .and_then(|s| s.get_string("wifi_addr"))
            .unwrap_or_default();
        let mut preset = 1usize;
        if let Some(s) = &cc.storage {
            preset = s.get_string("mirror_preset").and_then(|v| v.parse().ok()).unwrap_or(1);
        }
        let saved_zoom = cc
            .storage
            .and_then(|s| s.get_string("ui_zoom"))
            .and_then(|v| v.parse::<f32>().ok())
            .map(|z| z.clamp(0.8, 1.6))
            .unwrap_or(1.0);
        if (saved_zoom - 1.0).abs() > 0.001 {
            ctx.set_zoom_factor(saved_zoom);
        }

        let os_clipboard = arboard::Clipboard::new().ok();

        Ok(Self {
            rt,
            ctx,
            icons,
            thumbs,
            devices: Vec::new(),
            dev_rx,
            selected_serial: None,
            category: Category::Home,
            sidebar_expanded: true,
            wifi_input: saved_wifi,
            status_message: "免手机端应用模式：ADB 文件管理 + scrcpy 5.2 投屏协议".into(),
            status_until: None,
            show_about: false,
            show_help: false,
            show_settings: false,
            device_gen: 0,
            summary: PhoneSummary::default(),
            summary_loading: false,
            photos: Vec::new(),
            videos: Vec::new(),
            music: Vec::new(),
            apps: Vec::new(),
            loading_photos: false,
            loading_videos: false,
            loading_music: false,
            loading_apps: false,
            photos_error: None,
            photo_tab: 0,
            photo_album_filter: None,
            photo_grid: 168.0,
            timeline_scale: 0,
            timeline_scope: None,
            timeline_jump_to: None,
            video_tab: 0,
            music_tab: 0,
            music_folder_filter: None,
            sort_by: SortBy::DateDesc,
            search_text: String::new(),
            file_path: "/sdcard".into(),
            file_path_input: "/sdcard".into(),
            file_entries: Vec::new(),
            file_loading: false,
            file_view_grid: false,
            file_req_id: 0,
            file_req_counter: Arc::new(AtomicU64::new(1)),
            selected_files: HashSet::new(),
            preview_photo: None,
            confirm_dialog: None,
            input_dialog: None,
            transfer_progress: None,
            transfer_tx,
            transfer_rx,
            transfer_cancel: None,
            push_done_rx,
            push_done_tx,
            media_tx,
            media_rx,
            op_tx,
            op_rx,
            mirror: None,
            mirror_state: MirrorState::Stopped,
            mirror_has_video: true,
            mirror_tex: None,
            mirror_stream_size: (1080, 1920),
            mirror_frame_size: (0, 0),
            mirror_fps: 0.0,
            mirror_decode_ms: 0.0,
            mirror_device_name: String::new(),
            mirror_logs: VecDeque::new(),
            mirror_notice: String::new(),
            mirror_preset: preset,
            mirror_bitrate_mbps: 8.0,
            mirror_audio: false,
            mirror_stay_awake: true,
            mirror_clipboard_sync: true,
            mirror_show_log: false,
            mouse_dragging_mirror: false,
            last_mirror_click: None,
            clipboard_text: String::new(),
            device_clipboard: String::new(),
            os_clipboard,
            last_sent_clipboard: String::new(),
            app_selected: None,
            phone_text_input: String::new(),
            save_screenshot: false,
            pending_clipboard: None,
            manual_disconnect: false,
            auto_mirror_requested: false,
            select_anchor: None,
            marquee: None,
            select_all_requested: false,
            device_cache: HashMap::new(),
            device_switcher_open: false,
            switcher_anchor_rect: Rect::NOTHING,
            ui_zoom: saved_zoom,
            file_clipboard: None,
            video_view_grid: false,
            music_view_grid: false,
            video_thumbs,
            preview_video: None,
            marquee_cur_scroll: 0.0,
        })
    }

    fn setup_fonts(ctx: &egui::Context) {
        let mut fonts = egui::FontDefinitions::default();
        for candidate in [
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\Deng.ttf",
            r"C:\Windows\Fonts\simhei.ttf",
        ] {
            if let Ok(bytes) = std::fs::read(candidate) {
                fonts
                    .font_data
                    .insert("chinese_ui".into(), egui::FontData::from_owned(bytes).into());
                if let Some(prop) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                    prop.insert(0, "chinese_ui".into());
                }
                if let Some(mono) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                    mono.push("chinese_ui".into());
                }
                break;
            }
        }
        ctx.set_fonts(fonts);
    }

    fn setup_style(ctx: &egui::Context) {
        let mut style = (*ctx.style()).clone();
        style.visuals = egui::Visuals::light();
        style.visuals.panel_fill = BG_MAIN;
        style.visuals.window_fill = Color32::WHITE;
        style.visuals.window_stroke = Stroke::new(1.0, Color32::from_rgb(226, 229, 235));
        style.visuals.window_corner_radius = egui::CornerRadius::same(12);
        style.visuals.menu_corner_radius = egui::CornerRadius::same(10);
        style.visuals.faint_bg_color = Color32::from_rgb(246, 247, 250);
        style.visuals.extreme_bg_color = Color32::from_rgb(247, 248, 250);
        style.visuals.selection.bg_fill = ACCENT_BG;
        style.visuals.selection.stroke = Stroke::new(1.0, ACCENT);
        style.visuals.hyperlink_color = ACCENT_TEXT;

        let cr = egui::CornerRadius::same(8);
        style.visuals.widgets.noninteractive.corner_radius = cr;
        style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_MAIN);

        style.visuals.widgets.inactive.corner_radius = cr;
        style.visuals.widgets.inactive.weak_bg_fill = Color32::WHITE;
        style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(238, 241, 246);
        style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(220, 224, 231));
        style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_MAIN);
        style.visuals.widgets.inactive.expansion = 0.0;

        style.visuals.widgets.hovered.corner_radius = cr;
        style.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(255, 249, 235);
        style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(255, 242, 214);
        style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(242, 190, 92));
        style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT_MAIN);
        style.visuals.widgets.hovered.expansion = 0.0;

        style.visuals.widgets.active.corner_radius = cr;
        style.visuals.widgets.active.weak_bg_fill = Color32::from_rgb(255, 240, 206);
        style.visuals.widgets.active.bg_fill = Color32::from_rgb(248, 219, 152);
        style.visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
        style.visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT_MAIN);
        style.visuals.widgets.active.expansion = 0.0;

        style.visuals.widgets.open.corner_radius = cr;
        style.visuals.widgets.open.weak_bg_fill = Color32::from_rgb(247, 248, 250);
        style.visuals.widgets.open.bg_stroke = Stroke::new(1.0, Color32::from_rgb(220, 224, 231));

        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(11.0, 5.0);
        ctx.set_style(style);
    }

    pub fn serial(&self) -> Option<&str> {
        self.selected_serial.as_deref()
    }

    pub fn toast(&mut self, msg: impl Into<String>) {
        self.status_message = msg.into();
        self.status_until = Some(Instant::now() + Duration::from_secs(6));
    }

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status_message = msg.into();
        self.status_until = None;
    }

    pub fn select_device(&mut self, serial: &str) {
        self.switch_device_to(serial);
    }

    pub fn device_label(&self, serial: &str) -> String {
        if let Some(d) = self.devices.iter().find(|d| d.serial == serial) {
            if !d.model.is_empty() {
                return format!("{} ({})", d.model, d.serial);
            }
        }
        serial.to_string()
    }

    /// Switch the active phone without disconnecting any other connected phones.
    /// Each phone's browsing state is cached and restored on return; if a live mirror
    /// session was running it automatically restarts on the newly selected phone.
    pub fn switch_device_to(&mut self, serial: &str) {
        if self.selected_serial.as_deref() == Some(serial) {
            return;
        }
        let resume_mirror = self.mirror_state != MirrorState::Stopped && self.mirror_has_video;
        self.stop_mirror();
        self.stash_current_device();

        self.preview_photo = None;
        self.confirm_dialog = None;
        self.input_dialog = None;
        self.marquee = None;
        self.select_anchor = None;
        self.select_all_requested = false;
        self.device_switcher_open = false;

        self.device_gen += 1;
        let gen = self.device_gen;
        self.file_req_id = self.file_req_counter.fetch_add(1, Ordering::Relaxed);
        self.selected_serial = Some(serial.to_string());
        self.manual_disconnect = false;

        if let Some(c) = self.device_cache.remove(serial) {
            self.summary = c.summary;
            self.summary.serial = serial.to_string();
            self.photos = c.photos;
            self.videos = c.videos;
            self.music = c.music;
            self.apps = c.apps;
            self.photos_error = c.photos_error;
            self.file_path = c.file_path;
            self.file_path_input = c.file_path_input;
            self.file_entries = c.file_entries;
            self.selected_files = c.selected_files;
            self.select_anchor = c.select_anchor;
            self.category = c.category;
            self.photo_tab = c.photo_tab;
            self.photo_album_filter = c.photo_album_filter;
            self.timeline_scale = c.timeline_scale;
            self.timeline_scope = c.timeline_scope;
            self.search_text = c.search_text;
            self.video_tab = c.video_tab;
            self.music_tab = c.music_tab;
            self.music_folder_filter = c.music_folder_filter;
            self.file_loading = false;
            self.loading_photos = false;
            self.loading_videos = false;
            self.loading_music = false;
            self.loading_apps = false;
            // Show cached content instantly, then refresh quietly in the background.
            self.spawn_initial_device_load(serial, gen);
            if self.file_entries.is_empty() {
                let p = if self.file_path.is_empty() { "/sdcard".into() } else { self.file_path.clone() };
                self.load_file_dir(&p);
            }
        } else {
            self.category = Category::Home;
            self.summary = PhoneSummary { serial: serial.to_string(), ..Default::default() };
            self.photos.clear();
            self.videos.clear();
            self.music.clear();
            self.apps.clear();
            self.file_entries.clear();
            self.file_path = "/sdcard".into();
            self.file_path_input = "/sdcard".into();
            self.selected_files.clear();
            self.photo_album_filter = None;
            self.music_folder_filter = None;
            self.photo_tab = 0;
            self.video_tab = 0;
            self.music_tab = 0;
            self.timeline_scale = 0;
            self.timeline_scope = None;
            self.search_text.clear();
            self.photos_error = None;
            self.file_loading = false;
            self.summary_loading = true;
            self.loading_photos = true;
            self.loading_videos = true;
            self.loading_music = true;
            self.loading_apps = true;
            self.spawn_initial_device_load(serial, gen);
        }

        let label = self.device_label(serial);
        self.set_status(format!("当前设备：{}（多台可同时在线，点顶部切换栏一键换机）", label));
        if resume_mirror {
            self.start_mirror(true);
        }
    }

    fn stash_current_device(&mut self) {
        let Some(serial) = self.selected_serial.clone() else { return };
        let cache = DeviceCache {
            summary: std::mem::take(&mut self.summary),
            photos: std::mem::take(&mut self.photos),
            videos: std::mem::take(&mut self.videos),
            music: std::mem::take(&mut self.music),
            apps: std::mem::take(&mut self.apps),
            photos_error: self.photos_error.take(),
            file_path: std::mem::take(&mut self.file_path),
            file_path_input: std::mem::take(&mut self.file_path_input),
            file_entries: std::mem::take(&mut self.file_entries),
            selected_files: std::mem::take(&mut self.selected_files),
            select_anchor: self.select_anchor.take(),
            category: self.category,
            photo_tab: self.photo_tab,
            photo_album_filter: self.photo_album_filter.take(),
            timeline_scale: self.timeline_scale,
            timeline_scope: self.timeline_scope.take(),
            search_text: std::mem::take(&mut self.search_text),
            video_tab: self.video_tab,
            music_tab: self.music_tab,
            music_folder_filter: self.music_folder_filter.take(),
        };
        self.device_cache.insert(serial, cache);
    }

    fn spawn_initial_device_load(&mut self, serial: &str, gen: u64) {
        let rt = self.rt.clone();
        let serial_s = serial.to_string();
        let op_tx = self.op_tx.clone();
        let media_tx = self.media_tx.clone();
        let cx = self.ctx.clone();

        std::thread::spawn(move || {
            let (total, used, free) = rt.df_sdcard(&serial_s).unwrap_or((0, 0, 0));
            let model = rt.shell_str(&serial_s, "getprop ro.product.model").map(|s| s.trim().to_string()).unwrap_or_else(|_| serial_s.clone());
            let brand = rt.shell_str(&serial_s, "getprop ro.product.brand").map(|s| s.trim().to_string()).unwrap_or_default();
            let android = rt.shell_str(&serial_s, "getprop ro.build.version.release").map(|s| s.trim().to_string()).unwrap_or_default();
            let sdk = rt.shell_str(&serial_s, "getprop ro.build.version.sdk").map(|s| s.trim().to_string()).unwrap_or_default();
            let (battery, charging) = rt.battery(&serial_s);
            let mut summary = PhoneSummary {
                serial: serial_s.clone(),
                model,
                brand,
                android_release: android,
                sdk,
                battery_level: battery,
                charging,
                total_bytes: total,
                used_bytes: used,
                free_bytes: free,
                ..Default::default()
            };
            let _ = op_tx.send(OpMsg::Summary(gen, summary.clone()));
            cx.request_repaint();

            match rt.media_query(&serial_s, MediaKind::Image) {
                Ok(mut list) => {
                    sort_files(&mut list, &SortBy::DateDesc);
                    summary.photo_count = list.len();
                    summary.photo_bytes = list.iter().map(|f| f.size).sum();
                    let _ = media_tx.send(MediaMsg::Images(gen, Ok(list)));
                }
                Err(e) => {
                    let _ = media_tx.send(MediaMsg::Images(gen, Err(e.to_string())));
                }
            }
            match rt.media_query(&serial_s, MediaKind::Video) {
                Ok(mut list) => {
                    sort_files(&mut list, &SortBy::DateDesc);
                    summary.video_count = list.len();
                    summary.video_bytes = list.iter().map(|f| f.size).sum();
                    let _ = media_tx.send(MediaMsg::Videos(gen, Ok(list)));
                }
                Err(e) => {
                    let _ = media_tx.send(MediaMsg::Videos(gen, Err(e.to_string())));
                }
            }
            match rt.media_query(&serial_s, MediaKind::Audio) {
                Ok(mut list) => {
                    sort_files(&mut list, &SortBy::NameAsc);
                    summary.music_count = list.len();
                    summary.music_bytes = list.iter().map(|f| f.size).sum();
                    let _ = media_tx.send(MediaMsg::Audio(gen, Ok(list)));
                }
                Err(e) => {
                    let _ = media_tx.send(MediaMsg::Audio(gen, Err(e.to_string())));
                }
            }
            if let Ok(apps) = rt.list_apps(&serial_s) {
                summary.app_count = apps.len();
                let _ = media_tx.send(MediaMsg::Apps(gen, Ok(apps)));
            }
            summary.battery_level = rt.battery(&serial_s).0;
            let _ = op_tx.send(OpMsg::Summary(gen, summary));
            cx.request_repaint();
        });
    }

    pub fn disconnect_current(&mut self) {
        self.stash_current_device();
        self.manual_disconnect = true;
        self.stop_mirror();
        self.device_switcher_open = false;
        self.device_gen += 1;
        self.selected_serial = None;
        self.file_path = "/sdcard".into();
        self.file_path_input = "/sdcard".into();
        self.summary = PhoneSummary::default();
        self.photos.clear();
        self.videos.clear();
        self.music.clear();
        self.apps.clear();
        self.file_entries.clear();
        self.selected_files.clear();
        self.toast("已断开当前设备选择");
    }

    pub fn select_category(&mut self, cat: Category) {
        let changed = self.category != cat;
        self.category = cat;
        if changed {
            self.thumbs.cancel_pending();
            self.selected_files.clear();
            self.select_anchor = None;
            self.select_all_requested = false;
            self.search_text.clear();
            if cat == Category::Photo {
                self.timeline_jump_to = Some(0.0);
            }
            if cat == Category::File && self.file_entries.is_empty() && self.selected_serial.is_some() {
                self.load_file_dir("/sdcard");
            }
            if cat == Category::Download {
                self.load_file_dir("/sdcard/Download");
            }
        }
    }

    pub fn spawn_load_media(&mut self, kind: MediaKind) {
        let Some(serial) = self.selected_serial.clone() else { return };
        let gen = self.device_gen;
        let rt = self.rt.clone();
        let tx = self.media_tx.clone();
        let cx = self.ctx.clone();
        match kind {
            MediaKind::Image => self.loading_photos = true,
            MediaKind::Video => self.loading_videos = true,
            MediaKind::Audio => self.loading_music = true,
        }
        std::thread::spawn(move || {
            let res = rt.media_query(&serial, kind).map_err(|e| e.to_string());
            let _ = match kind {
                MediaKind::Image => tx.send(MediaMsg::Images(gen, res)),
                MediaKind::Video => tx.send(MediaMsg::Videos(gen, res)),
                MediaKind::Audio => tx.send(MediaMsg::Audio(gen, res)),
            };
            cx.request_repaint();
        });
    }

    pub fn spawn_load_apps(&mut self) {
        let Some(serial) = self.selected_serial.clone() else { return };
        let gen = self.device_gen;
        self.loading_apps = true;
        let rt = self.rt.clone();
        let tx = self.media_tx.clone();
        let cx = self.ctx.clone();
        std::thread::spawn(move || {
            let res = rt.list_apps(&serial).map_err(|e| e.to_string());
            let _ = tx.send(MediaMsg::Apps(gen, res));
            cx.request_repaint();
        });
    }

    pub fn load_file_dir(&mut self, path: &str) {
        let Some(serial) = self.selected_serial.clone() else { return };
        let path = path.trim_end_matches('/');
        let path = if path.is_empty() { "/" } else { path };
        self.file_path = path.to_string();
        self.file_path_input = path.to_string();
        self.file_loading = true;
        self.selected_files.clear();
        self.select_anchor = None;
        self.marquee = None;
        let req_id = self.file_req_counter.fetch_add(1, Ordering::Relaxed);
        self.file_req_id = req_id;
        let gen = self.device_gen;
        let rt = self.rt.clone();
        let tx = self.op_tx.clone();
        let cx = self.ctx.clone();
        let path_owned = path.to_string();
        std::thread::spawn(move || {
            let res = rt.list_dir(&serial, &path_owned).map_err(|e| e.to_string());
            let _ = tx.send(OpMsg::DirLoaded(gen, req_id, path_owned, res));
            cx.request_repaint();
        });
    }

    pub fn current_root(&self) -> &str {
        if self.category == Category::Download { "/sdcard/Download" } else { "/sdcard" }
    }

    pub fn selected_from(&self, pool: &[RemoteFile]) -> Vec<RemoteFile> {
        pool.iter()
            .filter(|f| self.selected_files.contains(&f.path))
            .cloned()
            .collect()
    }

    pub fn export_files(&mut self, files: Vec<RemoteFile>) {
        let Some(serial) = self.selected_serial.clone() else { return };
        if files.is_empty() {
            self.toast("请先选择要导出的项目");
            return;
        }
        if let Some(dir) = rfd::FileDialog::new().set_title("选择导出保存目录").pick_folder() {
            let cancel = Arc::new(AtomicBool::new(false));
            self.transfer_cancel = Some(cancel.clone());
            self.transfer_progress = Some(TransferProgress {
                label: "正在导出到 Windows...".into(),
                done: 0,
                total: files.len(),
                current_pct: 0.0,
            });
            let batch: Vec<(String, String, bool)> = files
                .into_iter()
                .map(|f| (f.path, f.name, f.is_dir))
                .collect();
            adb::spawn_pull_batch(&self.rt, &serial, batch, dir, cancel, self.transfer_tx.clone());
            self.toast("已开始导出，进度见底部状态栏");
        }
    }

    pub fn import_local_files(&mut self, paths: Vec<PathBuf>, target_dir: String) {
        let Some(serial) = self.selected_serial.clone() else { return };
        let files: Vec<PathBuf> = paths.into_iter().filter(|p| p.is_file()).collect();
        if files.is_empty() {
            self.toast("请选择要导入的文件（或直接拖入窗口）");
            return;
        }
        let rt_mk = self.rt.clone();
        let target_mkdir = target_dir.clone();
        let serial_mk = serial.clone();
        let _ = std::thread::spawn(move || {
            let _ = rt_mk.shell_raw(&serial_mk, &format!("mkdir -p {}", adb::sh_quote(&target_mkdir)));
        });
        let cancel = Arc::new(AtomicBool::new(false));
        self.transfer_cancel = Some(cancel.clone());
        self.transfer_progress = Some(TransferProgress {
            label: "正在导入到手机...".into(),
            done: 0,
            total: files.len(),
            current_pct: 0.0,
        });
        let (done_tx, done_rx) = unbounded::<Vec<String>>();
        // Bridge to typed push_done channel with generation tag.
        let gen = self.device_gen;
        let bridge_tx = self.push_done_tx.clone();
        std::thread::spawn(move || {
            if let Ok(list) = done_rx.recv() {
                let _ = bridge_tx.send((gen, list));
            }
        });
        adb::spawn_push_batch(&self.rt, &serial, files, &target_dir, cancel, self.transfer_tx.clone(), done_tx);
        self.toast(format!("正在导入到 {}", target_dir));
    }

    pub fn request_delete_files(&mut self, files: Vec<RemoteFile>) {
        if files.is_empty() {
            self.toast("请先选择要删除的项目");
            return;
        }
        let dir_count = files.iter().filter(|f| f.is_dir).count();
        let mut body = "注意：直接删除手机存储中的文件，不进入回收站，无法恢复！".to_string();
        if dir_count > 0 {
            body.push_str(&format!("\n其中包含 {} 个文件夹，内部所有内容也会一并删除。", dir_count));
        }
        body.push_str("\n\n按 Enter 确认删除，按 Esc 取消。");
        self.confirm_dialog = Some(ConfirmDialog {
            title: format!("确认要删除选中的 {} 个项目吗？", files.len()),
            body,
            confirm_label: "删除".into(),
            action: ConfirmAction::DeleteFiles(files),
        });
    }

    pub fn execute_delete_files(&mut self, files: Vec<RemoteFile>) {
        let Some(serial) = self.selected_serial.clone() else { return };
        let rt = self.rt.clone();
        let tx = self.op_tx.clone();
        let gen = self.device_gen;
        let cx = self.ctx.clone();
        self.set_status("正在删除文件...");
        std::thread::spawn(move || {
            let mut ok = true;
            let paths: Vec<String> = files.iter().map(|f| f.path.clone()).collect();
            for f in &files {
                let s = format!("rm -rf {} 2>/dev/null", adb::sh_quote(&f.path));
                if rt.shell_raw(&serial, &s).is_err() {
                    ok = false;
                }
            }
            rt.scan_media(&serial, &paths);
            let _ = tx.send(OpMsg::MutateDone(gen, format!("已处理 {} 个项目", files.len()), ok));
            cx.request_repaint();
        });
        self.selected_files.clear();
    }

    pub fn copy_cut_files(&mut self, files: Vec<RemoteFile>, cut: bool) {
        let Some(serial) = self.selected_serial.clone() else { return };
        if files.is_empty() {
            self.toast("请先选择要复制或剪切的文件");
            return;
        }
        let n = files.len();
        self.file_clipboard = Some(FileClipboard { serial, files, cut });
        if cut {
            self.toast(format!("已剪切 {} 项（粘贴前原文件保持不动），进入目标文件夹按 Ctrl+V 粘贴移动", n));
        } else {
            self.toast(format!("已复制 {} 项，进入目标文件夹后按 Ctrl+V 粘贴（重名自动加序号）", n));
        }
    }

    pub fn paste_clipboard_into(&mut self, target_dir: &str) {
        let Some(clip) = self.file_clipboard.clone() else {
            self.toast("剪贴板为空，先选中文件后点「复制」或「剪切」");
            return;
        };
        let Some(cur_serial) = self.selected_serial.clone() else { return };
        if clip.serial != cur_serial {
            self.toast("文件剪贴板来自另一台手机；跨手机转移请先「导出到电脑」再「导入文件」");
            return;
        }
        let target = target_dir.to_string();
        self.set_status(format!("正在手机内{}到 {}...", if clip.cut { "移动" } else { "复制" }, target));
        let rt = self.rt.clone();
        let tx = self.op_tx.clone();
        let cx = self.ctx.clone();
        let gen = self.device_gen;
        std::thread::spawn(move || {
            let res = rt.paste_files(&cur_serial, &clip.files, &target, clip.cut).map_err(|e| anyhow::anyhow!(e.to_string()));
            let _ = tx.send(OpMsg::PasteDone(gen, res));
            cx.request_repaint();
        });
    }

    pub fn open_video_preview(&mut self, file: RemoteFile, ordered_paths: Vec<String>) {
        let idx = ordered_paths.iter().position(|p| p == &file.path).unwrap_or(0);
        self.preview_video = Some(VideoPreviewState { file, paths: ordered_paths, index: idx });
    }

    pub fn play_video_on_pc(&mut self, file: &RemoteFile) {
        if let Some(serial) = self.selected_serial.clone() {
            let cached = self.video_thumbs.local_cached_path(&self.rt, &serial, file);
            if cached.exists() {
                self.toast(format!("已用系统播放器打开（本地已缓存）：{}", file.name));
                crate::adb::open_local_file(&cached);
                return;
            }
        }
        self.open_file_on_pc(&file.path, &file.name);
    }

    fn video_preview_modal_ui(&mut self, ctx: &egui::Context) {
        let Some(vp) = self.preview_video.as_ref() else { return };
        let file = vp.file.clone();
        let cur_idx = vp.index;
        let total = vp.paths.len();
        let serial = self.selected_serial.clone().unwrap_or_default();

        let tex_id = self.video_thumbs.get(&self.ctx, &self.rt, &serial, &file).map(|t| (t.id(), t.size_vec2()));
        let vinfo = self.video_thumbs.info(&serial, &file);
        let loading = self.video_thumbs.is_loading(&serial, &file);
        let codec_text = vinfo.as_ref().map(|v| v.codec_label.clone()).unwrap_or_else(|| format_ext_badge(&file));
        let res_text = vinfo.as_ref().filter(|v| v.width > 0 && v.height > 0).map(|v| format!("{}×{}", v.width, v.height)).unwrap_or_default();
        let dur_text = vinfo.as_ref().filter(|v| v.duration_ms > 0).map(|v| {
            let s = v.duration_ms / 1000;
            if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) }
        }).unwrap_or_else(|| file.duration_string());

        let mut close = false;
        let mut prev = false;
        let mut next = false;
        let mut play = false;
        let mut delete_cur = false;

        let keys = ctx.input(|i| (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight), i.key_pressed(egui::Key::Space), i.key_pressed(egui::Key::Delete)));
        if keys.0 { close = true; }
        if keys.1 { prev = true; }
        if keys.2 { next = true; }
        if keys.3 { play = true; }
        if keys.4 { delete_cur = true; }

        let short_name = file.name.clone();
        egui::Window::new("预览视频")
            .id(egui::Id::new("video_preview_win"))
            .title_bar(false)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(880.0, 680.0))
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(Color32::WHITE)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(226, 229, 235)))
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(16, 14)),
            )
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(32.0);
                    ui.label(RichText::new(&short_name).size(14.5).color(TEXT_MAIN).strong());
                    if total > 1 {
                        ui.label(RichText::new(format!("{}/{}", cur_idx + 1, total)).size(12.5).color(ACCENT_TEXT).strong());
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("关闭 Esc").clicked() { close = true; }
                        if ui.button("导出到电脑").clicked() { self.export_files(vec![file.clone()]); }
                        if ui.add(egui::Button::new(RichText::new("在电脑播放").color(Color32::from_rgb(58, 40, 4)).strong()).fill(ACCENT).stroke(Stroke::NONE).corner_radius(8).min_size(Vec2::new(96.0, 30.0))).clicked() {
                            play = true;
                        }
                        if total > 1 && ui.button("下一张 ›").clicked() { next = true; }
                        if total > 1 && ui.button("‹ 上一张").clicked() { prev = true; }
                    });
                });
                ui.add_space(8.0);
                let avail_w = ui.available_width().clamp(320.0, 1100.0);
                let avail_h = (ui.available_height() - 60.0).clamp(220.0, 500.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, avail_h), Sense::hover());
                ui.painter().rect_filled(rect, 10, Color32::from_rgb(22, 23, 27));
                let pad = rect.shrink(12.0);
                if let Some((id, sz)) = tex_id {
                    let scale = (pad.width() / sz.x).min(pad.height() / sz.y);
                    let dst = Rect::from_center_size(pad.center(), sz * scale);
                    ui.painter().image(id, dst, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    let cr = ui.interact(dst, egui::Id::new("video_preview_frame_click"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if cr.clicked() { play = true; }
                } else {
                    let c = rect.center() + Vec2::new(0.0, -24.0);
                    ui.painter().circle_filled(c, 40.0, Color32::from_rgba_unmultiplied(244, 174, 46, 215));
                    let t1 = Pos2::new(c.x - 10.0, c.y - 17.0);
                    let t2 = Pos2::new(c.x - 10.0, c.y + 17.0);
                    let t3 = Pos2::new(c.x + 19.0, c.y);
                    let wst = Stroke::new(5.0, Color32::WHITE);
                    ui.painter().line_segment([t1, t3], wst);
                    ui.painter().line_segment([t3, t2], wst);
                    ui.painter().line_segment([t2, t1], wst);
                    let msg = if loading { "正在从手机提取视频信息与首帧..." } else { "点击「在电脑播放」或下方画面按钮观看原片" };
                    ui.painter().text(Pos2::new(rect.center().x, c.y + 66.0), egui::Align2::CENTER_CENTER, msg, egui::FontId::proportional(15.0), Color32::from_rgb(230, 233, 240));
                    if vinfo.is_some() && tex_id.is_none() && !loading {
                        ui.painter().text(Pos2::new(rect.center().x, c.y + 92.0), egui::Align2::CENTER_CENTER, "该视频编码（如 H.265）不支持内置首帧解码，可用系统播放器高清播放", egui::FontId::proportional(12.0), Color32::from_rgb(150, 158, 175));
                    }
                    let pc_btn = Rect::from_center_size(Pos2::new(rect.center().x, rect.bottom() - 42.0), Vec2::new(168.0, 34.0));
                    if ui.put(pc_btn, egui::Button::new(RichText::new("在电脑播放此视频").color(Color32::from_rgb(58, 40, 4)).strong()).fill(ACCENT).stroke(Stroke::NONE).corner_radius(17.0)).clicked() {
                        play = true;
                    }
                }

                // Top-left info badges on canvas (drawn last so they sit over the frame).
                let mut badge = codec_text.clone();
                if !res_text.is_empty() { badge.push_str(&format!("  ·  {}", res_text)); }
                if dur_text != "-" && !dur_text.is_empty() { badge.push_str(&format!("  ·  {}", dur_text)); }
                let bp = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.make_persistent_id("vp_badge")));
                let tw = bp.layout(badge.clone(), egui::FontId::proportional(12.0), Color32::WHITE, f32::INFINITY).size().x;
                let br = Rect::from_min_size(rect.left_top() + Vec2::new(14.0, 14.0), Vec2::new(tw + 22.0, 26.0));
                bp.rect_filled(br, 13.0, Color32::from_rgba_unmultiplied(20, 22, 28, 185));
                bp.text(br.left_center() + Vec2::new(11.0, 0.0), egui::Align2::LEFT_CENTER, badge, egui::FontId::proportional(12.0), Color32::WHITE);

                ui.allocate_exact_size(Vec2::new(avail_w, 22.0), Sense::hover());
                ui.painter().text(Pos2::new(rect.left() + 2.0, rect.bottom() + 6.0), egui::Align2::LEFT_TOP, format!("{}  ·  {}", fmt_bytes(file.size), file.path), egui::FontId::proportional(11.0), TEXT_SUB);
                ui.painter().text(Pos2::new(rect.right() - 2.0, rect.bottom() + 6.0), egui::Align2::RIGHT_TOP, "Space 播放 · Del 删除 · Esc 关闭", egui::FontId::proportional(11.0), TEXT_SUB);
            });

        if prev {
            if let Some(p) = self.preview_video.as_mut().filter(|p| !p.paths.is_empty()) {
                p.index = if p.index == 0 { p.paths.len() - 1 } else { p.index - 1 };
                let np = p.paths[p.index].clone();
                if let Some(nf) = self.videos.iter().find(|f| f.path == np).cloned() { p.file = nf; }
            }
        }
        if next {
            if let Some(p) = self.preview_video.as_mut().filter(|p| !p.paths.is_empty()) {
                p.index = (p.index + 1) % p.paths.len();
                let np = p.paths[p.index].clone();
                if let Some(nf) = self.videos.iter().find(|f| f.path == np).cloned() { p.file = nf; }
            }
        }
        if play {
            self.play_video_on_pc(&file);
        }
        if delete_cur {
            self.preview_video = None;
            self.request_delete_files(vec![file]);
        } else if close {
            self.preview_video = None;
        }
    }

    pub fn refresh_after_mutation(&mut self) {
        if self.category == Category::File || self.category == Category::Download {
            let p = self.file_path.clone();
            self.load_file_dir(&p);
        }
        self.spawn_load_media(MediaKind::Image);
        self.spawn_load_media(MediaKind::Video);
        self.spawn_load_media(MediaKind::Audio);
    }

    pub fn open_preview(&mut self, paths: Vec<String>, index: usize) {
        if paths.is_empty() || index >= paths.len() {
            return;
        }
        self.preview_photo = Some(PreviewState {
            paths,
            index,
            texture: None,
            loading: true,
            path: String::new(),
            error: None,
        });
        self.load_preview_current();
    }

    pub fn load_preview_current(&mut self) {
        let Some(serial) = self.selected_serial.clone() else { return };
        let Some(p) = self.preview_photo.as_mut() else { return };
        let path = p.paths[p.index].clone();
        p.path = path.clone();
        p.texture = None;
        p.loading = true;
        p.error = None;
        let gen = self.device_gen;
        let rt = self.rt.clone();
        let tx = self.op_tx.clone();
        let cx = self.ctx.clone();
        std::thread::spawn(move || {
            let res = rt.pull_bytes(&serial, &path).and_then(|bytes| {
                let img = image::load_from_memory(&bytes).map_err(|e| anyhow::anyhow!("图片解码失败: {}", e))?;
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                Ok((w as usize, h as usize, rgba.into_raw()))
            });
            let mapped = res.map_err(|e| e.to_string());
            let _ = tx.send(OpMsg::PreviewLoaded(gen, path, mapped));
            cx.request_repaint();
        });
    }

    pub fn open_file_on_pc(&mut self, remote: &str, name: &str) {
        let Some(serial) = self.selected_serial.clone() else { return };
        let safe = adb::sanitize_filename(name);
        let local = self.rt.cache_dir().join("open").join(&safe);
        let remote_s = remote.to_string();
        let name_s = name.to_string();
        let rt = self.rt.clone();
        let tx = self.op_tx.clone();
        let gen = self.device_gen;
        let cx = self.ctx.clone();
        self.set_status(format!("正在提取 {} 到电脑...", name_s));
        std::thread::spawn(move || {
            let r = rt.pull_one(&serial, &remote_s, &local);
            if r.is_ok() {
                let _ = tx.send(OpMsg::OpenReady(gen, local));
            } else {
                let _ = tx.send(OpMsg::MutateDone(gen, format!("无法打开 {}: {}", name_s, r.err().map(|e| e.to_string()).unwrap_or_default()), false));
            }
            cx.request_repaint();
        });
    }

    pub fn now_seq() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(1)
            .max(1)
    }

    pub fn press_key(&self, keycode: i32) {
        self.send_mirror_cmd(ControlCmd::Key { action: crate::mirror::ACTION_DOWN, keycode });
        self.send_mirror_cmd(ControlCmd::Key { action: crate::mirror::ACTION_UP, keycode });
    }

    pub fn send_mirror_cmd(&self, cmd: ControlCmd) {
        if let Some(m) = &self.mirror {
            let _ = m.cmd_tx.send(cmd);
        }
    }

    pub fn current_mirror_config(&self, video: bool) -> MirrorConfig {
        let (size, fps) = match self.mirror_preset {
            0 => (720, 30),
            1 => (1080, 60),
            _ => (1920, 60),
        };
        MirrorConfig {
            video,
            audio: video && self.mirror_audio,
            max_size: size,
            bit_rate: (self.mirror_bitrate_mbps.max(1.0) * 1_000_000.0) as u32,
            max_fps: fps,
            clipboard_autosync: self.mirror_clipboard_sync,
            stay_awake: self.mirror_stay_awake,
            power_on: true,
        }
    }

    pub fn start_mirror(&mut self, video: bool) {
        let Some(serial) = self.selected_serial.clone() else { return };
        self.stop_mirror();
        self.mirror_has_video = video;
        self.mirror_state = MirrorState::Starting;
        self.mirror_notice.clear();
        self.mirror_logs.clear();
        self.mirror_tex = None;
        let cfg = self.current_mirror_config(video);
        let session = mirror::spawn_mirror(self.rt.clone(), serial, cfg, self.ctx.clone());
        self.mirror = Some(session);
        if video {
            self.category = Category::Mirror;
            self.set_status("正在启动 scrcpy 投屏...");
        } else {
            self.set_status("正在启动剪贴板后台通道...");
        }
    }

    pub fn stop_mirror(&mut self) {
        if let Some(m) = self.mirror.take() {
            m.stop();
        }
        self.mirror_state = MirrorState::Stopped;
        self.mouse_dragging_mirror = false;
    }

    fn scan_mirror(&mut self) {
        loop {
            if let Some(m) = &self.mirror {
                match m.events.try_recv() {
                    Ok(ev) => self.handle_mirror_event(ev),
                    Err(_) => break,
                }
            } else {
                break;
            }
        }
    }

    fn handle_mirror_event(&mut self, ev: MirrorEvent) {
        match ev {
            MirrorEvent::Log(line) => {
                if self.mirror_logs.len() > 160 {
                    self.mirror_logs.pop_front();
                }
                self.mirror_logs.push_back(line);
            }
            MirrorEvent::Connected { device_name } => {
                self.mirror_device_name = device_name;
                self.mirror_state = MirrorState::Running;
                self.mirror_notice.clear();
                if let Some(text) = self.pending_clipboard.take() {
                    self.send_mirror_cmd(ControlCmd::SetClipboard { text, paste: false, sequence: Self::now_seq() });
                }
            }
            MirrorEvent::Size(w, h) => {
                self.mirror_stream_size = (w.min(u16::MAX as u32) as u16, h.min(u16::MAX as u32) as u16);
            }
            MirrorEvent::Frame { rgb, width, height, fps, decode_ms } => {
                let ci = egui::ColorImage::from_rgb([width, height], &rgb);
                if self.save_screenshot {
                    self.save_screenshot = false;
                    let w = width as u32;
                    let h = height as u32;
                    let dir = std::env::var_os("USERPROFILE")
                        .map(std::path::PathBuf::from)
                        .unwrap_or_else(std::env::temp_dir)
                        .join("Pictures")
                        .join("HandShaker-截图");
                    let _ = std::fs::create_dir_all(&dir);
                    let name = format!("screenshot_{}.png", chrono::Local::now().format("%Y%m%d_%H%M%S"));
                    let path = dir.join(name);
                    let path_toast = path.clone();
                    std::thread::spawn(move || {
                        let _ = image::save_buffer(&path, &rgb, w, h, image::ColorType::Rgb8);
                    });
                    self.toast(format!("截图已保存到 {}", path_toast.display()));
                }
                if let Some(tex) = self.mirror_tex.as_mut() {
                    tex.set(ci, TextureOptions::LINEAR);
                } else {
                    self.mirror_tex = Some(self.ctx.load_texture("scrcpy_frame", ci, TextureOptions::LINEAR));
                }
                self.mirror_frame_size = (width, height);
                self.mirror_fps = fps;
                self.mirror_decode_ms = decode_ms;
                if self.mirror_state != MirrorState::Running {
                    self.mirror_state = MirrorState::Running;
                }
            }
            MirrorEvent::DeviceClipboard(text) => {
                self.device_clipboard = text.clone();
                if self.mirror_clipboard_sync {
                    if let Some(cb) = self.os_clipboard.as_mut() {
                        let _ = cb.set_text(text);
                    }
                }
            }
            MirrorEvent::Closed(reason) => {
                self.mirror = None;
                self.mirror_state = MirrorState::Stopped;
                self.mouse_dragging_mirror = false;
                if reason != "已停止" {
                    self.mirror_notice = reason.clone();
                    self.set_status(format!("投屏结束: {}", reason));
                }
            }
        }
    }

    fn drain_background(&mut self) {
        self.thumbs.drain(&self.ctx);
        self.video_thumbs.drain(&self.ctx);
        self.scan_mirror();

        while let Ok(list) = self.dev_rx.try_recv() {
            let auto_pick = if self.selected_serial.is_none() && !self.manual_disconnect {
                list.iter().find(|d| d.state == "device").map(|d| d.serial.clone())
            } else { None };
            self.devices = list;
            if let Some(s) = auto_pick {
                self.select_device(&s);
            }
            if let Some(cur) = &self.selected_serial {
                let still = self.devices.iter().any(|d| &d.serial == cur && d.state == "device");
                if !still {
                    self.stop_mirror();
                    self.stash_current_device();
                    self.preview_photo = None;
                    self.confirm_dialog = None;
                    self.input_dialog = None;
                    self.selected_serial = None;
                    self.device_gen += 1;
                    let next_online = self.devices.iter().find(|d| d.state == "device").map(|d| d.serial.clone());
                    if let Some(next) = next_online {
                        self.toast(format!("当前设备已离线，自动切换到 {}", self.device_label(&next)));
                        self.switch_device_to(&next);
                    } else {
                        self.toast("当前设备已离线或断开 ADB 连接");
                    }
                }
            }
        }

        while let Ok(msg) = self.media_rx.try_recv() {
            match msg {
                MediaMsg::Images(gen, res) if gen == self.device_gen => {
                    self.loading_photos = false;
                    match res {
                        Ok(list) => {
                            self.summary.photo_count = list.len();
                            self.summary.photo_bytes = list.iter().map(|f| f.size).sum();
                            self.photos = list;
                            self.photos_error = None;
                        }
                        Err(e) => self.photos_error = Some(e),
                    }
                }
                MediaMsg::Videos(gen, res) if gen == self.device_gen => {
                    self.loading_videos = false;
                    if let Ok(list) = res {
                        self.summary.video_count = list.len();
                        self.summary.video_bytes = list.iter().map(|f| f.size).sum();
                        self.videos = list;
                    }
                }
                MediaMsg::Audio(gen, res) if gen == self.device_gen => {
                    self.loading_music = false;
                    if let Ok(list) = res {
                        self.summary.music_count = list.len();
                        self.summary.music_bytes = list.iter().map(|f| f.size).sum();
                        self.music = list;
                    }
                }
                MediaMsg::Apps(gen, res) if gen == self.device_gen => {
                    self.loading_apps = false;
                    if let Ok(list) = res {
                        self.summary.app_count = list.len();
                        self.apps = list;
                    }
                }
                _ => {}
            }
        }

        while let Ok(msg) = self.op_rx.try_recv() {
            match msg {
                OpMsg::ConnectResult(addr, res) => match res {
                    Ok(_) => {
                        self.wifi_input = addr.clone();
                        if addr.contains(':') { self.rt.add_known_wireless(&addr); }
                        self.select_device(&addr);
                        self.toast(format!("已连接并切换到 {}", addr));
                    }
                    Err(e) => {
                        self.toast(format!("连接 {} 失败: {}", addr, e));
                    }
                },
                OpMsg::Summary(gen, s) if gen == self.device_gen => {
                    self.summary_loading = false;
                    // Preserve already-updated media counts if newer.
                    let (pc, pb, mc, mb, vc, vb, ac) = (
                        self.summary.photo_count.max(s.photo_count),
                        self.summary.photo_bytes.max(s.photo_bytes),
                        self.summary.music_count.max(s.music_count),
                        self.summary.music_bytes.max(s.music_bytes),
                        self.summary.video_count.max(s.video_count),
                        self.summary.video_bytes.max(s.video_bytes),
                        self.summary.app_count.max(s.app_count),
                    );
                    self.summary = s;
                    self.summary.photo_count = pc;
                    self.summary.photo_bytes = pb;
                    self.summary.music_count = mc;
                    self.summary.music_bytes = mb;
                    self.summary.video_count = vc;
                    self.summary.video_bytes = vb;
                    self.summary.app_count = ac;
                }
                OpMsg::DirLoaded(gen, req_id, path, res) if gen == self.device_gen && req_id == self.file_req_id => {
                    self.file_loading = false;
                    match res {
                        Ok(mut list) => {
                            sort_files(&mut list, &self.sort_by);
                            self.file_entries = list;
                            self.file_path = path;
                        }
                        Err(e) => {
                            self.file_entries.clear();
                            self.toast(format!("无法打开目录 {}: {}", path, e));
                        }
                    }
                }
                OpMsg::PreviewLoaded(gen, path, res) if gen == self.device_gen => {
                    if let Some(p) = self.preview_photo.as_mut() {
                        if p.path == path {
                            p.loading = false;
                            match res {
                                Ok((w, h, rgba)) => {
                                    let ci = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
                                    p.texture = Some(self.ctx.load_texture(format!("preview_{}", path), ci, TextureOptions::LINEAR));
                                }
                                Err(e) => p.error = Some(e),
                            }
                        }
                    }
                }
                OpMsg::OpenReady(gen, path) if gen == self.device_gen => {
                    self.set_status(format!("已用系统默认程序打开 {}", path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()));
                    adb::open_local_file(&path);
                }
                OpMsg::MutateDone(gen, msg, ok) if gen == self.device_gen => {
                    self.toast(format!("{}{}", msg, if ok { "" } else { "（部分操作失败，请检查权限）" }));
                    self.refresh_after_mutation();
                }
                OpMsg::PasteDone(gen, res) if gen == self.device_gen => {
                    self.file_loading = false;
                    match res {
                        Ok((ok, total)) => {
                            if self.file_clipboard.as_ref().map(|c| c.cut).unwrap_or(false) {
                                self.file_clipboard = None;
                            }
                            self.toast(format!("已在手机内粘贴完成：成功 {} / {} 项", ok, total));
                            self.refresh_after_mutation();
                        }
                        Err(e) => {
                            self.toast(format!("粘贴未完成：{}", e));
                        }
                    }
                }
                _ => {}
            }
        }

        while let Ok(p) = self.transfer_rx.try_recv() {
            self.transfer_progress = Some(p);
        }
        while let Ok((gen, pushed)) = self.push_done_rx.try_recv() {
            if gen == self.device_gen {
                self.transfer_progress = None;
                self.transfer_cancel = None;
                self.toast(format!("文件导入完成，成功 {} 个", pushed.len()));
                if self.category == Category::File || self.category == Category::Download {
                    let p = self.file_path.clone();
                    self.load_file_dir(&p);
                } else if self.category == Category::Photo {
                    self.spawn_load_media(MediaKind::Image);
                }
            }
        }
    }

    pub fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        let paths: Vec<PathBuf> = dropped.into_iter().filter_map(|f| f.path).collect();
        if paths.is_empty() || self.selected_serial.is_none() {
            return;
        }
        match self.category {
            Category::Photo => {
                self.import_local_files(paths, "/sdcard/Pictures/HandShaker".into());
            }
            Category::File => self.import_local_files(paths, self.file_path.clone()),
            Category::Download => self.import_local_files(paths, "/sdcard/Download".into()),
            _ => self.import_local_files(paths, "/sdcard/Download".into()),
        }
    }

    fn draw_title_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("hs_titlebar")
            .exact_height(44.0)
            .frame(egui::Frame {
                fill: BG_TITLE,
                inner_margin: egui::Margin::ZERO,
                stroke: Stroke::NONE,
                ..Default::default()
            })
            .show(ctx, |ui| {
                let rect = ui.available_rect_before_wrap();
                let painter = ui.painter().clone();
                painter.rect_filled(rect, 0.0, BG_TITLE);
                painter.line_segment(
                    [rect.left_bottom(), rect.right_bottom()],
                    Stroke::new(1.0, BORDER),
                );

                let logo_rect = Rect::from_min_size(rect.left_top() + Vec2::new(14.0, 10.0), Vec2::new(24.0, 24.0));
                self.icons.paint(ui, "logo", logo_rect);
                painter.text(
                    Pos2::new(logo_rect.right() + 8.0, rect.top() + 14.0),
                    egui::Align2::LEFT_TOP,
                    "HandShaker",
                    egui::FontId::proportional(15.5),
                    TEXT_MAIN,
                );
                painter.text(
                    Pos2::new(logo_rect.right() + 124.0, rect.top() + 17.0),
                    egui::Align2::LEFT_TOP,
                    "Rust · 免手机端应用",
                    egui::FontId::proportional(11.0),
                    TEXT_SUB,
                );

                let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                let btn_w = 42.0;
                let close_rect = Rect::from_min_max(
                    Pos2::new(rect.right() - btn_w, rect.top()),
                    rect.right_bottom(),
                );
                let max_rect = Rect::from_min_max(close_rect.left_top() - Vec2::new(btn_w, 0.0), close_rect.left_bottom());
                let min_rect = Rect::from_min_max(max_rect.left_top() - Vec2::new(btn_w, 0.0), max_rect.left_bottom());

                let close_r = ui.interact(close_rect, egui::Id::new("win_close"), Sense::click());
                let max_r = ui.interact(max_rect, egui::Id::new("win_max"), Sense::click());
                let min_r = ui.interact(min_rect, egui::Id::new("win_min"), Sense::click());

                if close_r.hovered() {
                    painter.rect_filled(close_rect, 0.0, Color32::from_rgb(224, 80, 72));
                } else if max_r.hovered() || min_r.hovered() {
                    let r = if max_r.hovered() { max_rect } else { min_rect };
                    painter.rect_filled(r, 0.0, Color32::from_rgb(228, 228, 222));
                }
                let close_col = if close_r.hovered() { Color32::WHITE } else { TEXT_MAIN };
                painter.text(close_rect.center(), egui::Align2::CENTER_CENTER, "✕", egui::FontId::proportional(13.0), close_col);
                painter.text(max_rect.center(), egui::Align2::CENTER_CENTER, if maximized { "❐" } else { "□" }, egui::FontId::proportional(13.0), TEXT_MAIN);
                painter.text(min_rect.center(), egui::Align2::CENTER_CENTER, "—", egui::FontId::proportional(13.0), TEXT_MAIN);

                if close_r.clicked() {
                    self.stop_mirror();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                if max_r.clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                }
                if min_r.clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }

                // Title-bar utility buttons
                let settings_r = Rect::from_min_size(min_rect.left_top() - Vec2::new(48.0, 0.0), Vec2::new(44.0, 44.0));
                let help_r = Rect::from_min_size(settings_r.left_top() - Vec2::new(48.0, 0.0), Vec2::new(44.0, 44.0));
                if ui.put(help_r, egui::Button::new(RichText::new("帮助").size(12.0).color(TEXT_SUB)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE)).clicked() {
                    self.show_help = !self.show_help;
                }
                if ui.put(settings_r, egui::Button::new(RichText::new("设置").size(12.0).color(TEXT_SUB)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE)).clicked() {
                    self.show_settings = !self.show_settings;
                }

                let drag_outer = Rect::from_min_max(
                    Pos2::new(logo_rect.right_top().x + 160.0, rect.top() + 6.0),
                    help_r.left_bottom(),
                );
                self.switcher_anchor_rect = Rect::NOTHING;

                let attach_drag = |ui: &mut egui::Ui, r: Rect, id: &str| {
                    if r.width() > 8.0 {
                        let resp = ui.interact(r, egui::Id::new(id), Sense::click_and_drag());
                        if resp.drag_started() {
                            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                        }
                        if resp.double_clicked() {
                            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                        }
                    }
                };

                if self.selected_serial.is_some() && drag_outer.width() > 300.0 {
                    let online_count = self.devices.iter().filter(|d| d.state == "device").count().max(1);
                    let short_name = if !self.summary.model.is_empty() {
                        self.summary.model.clone()
                    } else {
                        self.serial().unwrap_or("设备").to_string()
                    };
                    let label = if online_count > 1 {
                        format!("{} · {} 台在线", short_name, online_count)
                    } else {
                        short_name.clone()
                    };
                    let text_w = painter.layout(label.clone(), egui::FontId::proportional(12.5), TEXT_MAIN, f32::INFINITY).size().x;
                    let pill_w = (text_w + 58.0).clamp(176.0, (drag_outer.width() - 24.0).max(176.0)).min(drag_outer.width() - 16.0);
                    let cx = drag_outer.center().x.clamp(
                        drag_outer.left() + pill_w * 0.5 + 6.0,
                        drag_outer.right() - pill_w * 0.5 - 6.0,
                    );
                    let pill_rect = Rect::from_center_size(Pos2::new(cx, rect.center().y), Vec2::new(pill_w, 30.0));
                    let pr = ui.interact(pill_rect, egui::Id::new("titlebar_device_switch"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    let fill = if self.device_switcher_open || pr.hovered() {
                        Color32::from_rgb(255, 248, 232)
                    } else {
                        Color32::from_rgb(239, 241, 246)
                    };
                    painter.rect_filled(pill_rect, 15.0, fill);
                    painter.rect_stroke(pill_rect, 15.0, Stroke::new(1.0, if self.device_switcher_open { ACCENT } else { Color32::from_rgb(214, 218, 226) }), egui::StrokeKind::Inside);
                    painter.circle_filled(Pos2::new(pill_rect.left() + 16.0, pill_rect.center().y), 4.0, Color32::from_rgb(76, 180, 96));
                    painter.text(Pos2::new(pill_rect.left() + 26.0, pill_rect.center().y), egui::Align2::LEFT_CENTER, &label, egui::FontId::proportional(12.5), TEXT_MAIN);
                    let ch_y = pill_rect.center().y - 1.0;
                    let ch_x = pill_rect.right() - 14.0;
                    painter.line_segment([Pos2::new(ch_x - 4.0, ch_y - 2.0), Pos2::new(ch_x, ch_y + 2.0)], Stroke::new(1.4, TEXT_SUB));
                    painter.line_segment([Pos2::new(ch_x, ch_y + 2.0), Pos2::new(ch_x + 4.0, ch_y - 2.0)], Stroke::new(1.4, TEXT_SUB));
                    if pr.clicked() {
                        self.device_switcher_open = !self.device_switcher_open;
                    }
                    self.switcher_anchor_rect = pill_rect;

                    attach_drag(ui, Rect::from_min_max(drag_outer.min, Pos2::new(pill_rect.left() - 3.0, drag_outer.bottom())), "win_drag_left");
                    attach_drag(ui, Rect::from_min_max(Pos2::new(pill_rect.right() + 3.0, drag_outer.top()), drag_outer.right_bottom()), "win_drag_right");
                } else {
                    attach_drag(ui, drag_outer, "win_drag");
                    painter.text(
                        drag_outer.center(),
                        egui::Align2::CENTER_CENTER,
                        self.serial().unwrap_or("HandShaker File Manager"),
                        egui::FontId::proportional(12.0),
                        TEXT_SUB,
                    );
                }
            });
    }

    fn draw_status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("hs_statusbar")
            .exact_height(30.0)
            .frame(egui::Frame {
                fill: BG_TITLE,
                inner_margin: egui::Margin::symmetric(12, 3),
                stroke: Stroke::NONE,
                ..Default::default()
            })
            .show(ctx, |ui| {
                let rect = ui.available_rect_before_wrap();
                ui.painter().line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, BORDER));
                ui.horizontal(|ui| {
                    ui.set_height(24.0);
                    if self.selected_serial.is_some() {
                        ui.painter().circle_filled(Pos2::new(ui.cursor().min.x + 5.0, ui.cursor().center().y), 3.5, Color32::from_rgb(76, 180, 96));
                        ui.add_space(14.0);
                        ui.label(RichText::new(format!("{} 张图片 · {} 个视频 · {} 首音乐", self.summary.photo_count, self.summary.video_count, self.summary.music_count)).size(11.5).color(TEXT_SUB));
                        if !self.selected_files.is_empty() {
                            ui.separator();
                            ui.label(RichText::new(format!("已选 {} 项", self.selected_files.len())).size(11.5).color(ACCENT_TEXT).strong());
                        }
                    }
                    if let Some(tp) = &self.transfer_progress {
                        ui.separator();
                        ui.label(RichText::new(format!("{} ({}/{})", tp.label, tp.done, tp.total)).size(11.5).color(TEXT_MAIN));
                        ui.add(egui::ProgressBar::new((tp.done as f32 / tp.total.max(1) as f32).clamp(0.0, 1.0)).desired_width(120.0));
                        if ui.small_button("取消").clicked() {
                            if let Some(c) = &self.transfer_cancel {
                                c.store(true, Ordering::Relaxed);
                            }
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new("ADB + scrcpy 5.2 · 不安装手机 APK").size(11.0).color(TEXT_SUB));
                        if !self.status_message.is_empty() {
                            ui.separator();
                            ui.label(RichText::new(&self.status_message).size(11.5).color(TEXT_SUB)).on_hover_text(&self.status_message);
                        }
                    });
                });
            });
    }

    fn draw_sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("hs_sidebar")
            .exact_width(210.0)
            .resizable(false)
            .frame(egui::Frame {
                fill: BG_SIDEBAR,
                inner_margin: egui::Margin::symmetric(10, 10),
                stroke: Stroke::NONE,
                ..Default::default()
            })
            .show(ctx, |ui| {
                ui.painter().rect_filled(ui.max_rect(), 0.0, BG_SIDEBAR);
                ui.painter().line_segment(
                    [ui.max_rect().right_top(), ui.max_rect().right_bottom()],
                    Stroke::new(1.0, BORDER),
                );
                if let Some(serial) = self.selected_serial.clone() {
                    let name = if self.summary.model.is_empty() { serial.clone() } else { self.summary.model.clone() };
                    let card_rect = Rect::from_min_size(ui.cursor().min, Vec2::new(190.0, 92.0));
                    let r = ui.interact(card_rect, egui::Id::new("side_phone_card"), Sense::click());
                    let is_home = self.category == Category::Home;
                    ui.painter().rect_filled(
                        card_rect,
                        12,
                        if is_home || r.hovered() { Color32::WHITE } else { Color32::from_rgb(251, 251, 253) },
                    );
                    ui.painter().rect_stroke(card_rect, 12, Stroke::new(1.0, if is_home { Color32::from_rgb(242, 200, 120) } else { BORDER }), egui::StrokeKind::Inside);
                    self.icons.paint(ui, "phone", Rect::from_center_size(card_rect.left_center() + Vec2::new(24.0, -4.0), Vec2::new(28.0, 52.0)));
                    ui.painter().text(card_rect.left_top() + Vec2::new(54.0, 14.0), egui::Align2::LEFT_TOP, &name, egui::FontId::proportional(14.0), TEXT_MAIN);
                    let batt_key = self.icons.battery_key(self.summary.battery_level);
                    self.icons.paint(ui, batt_key, Rect::from_min_size(card_rect.left_top() + Vec2::new(54.0, 36.0), Vec2::new(22.0, 22.0)));
                    let batt_text = if self.summary.battery_level >= 0 {
                        format!("{}%{}", self.summary.battery_level, if self.summary.charging { " 充电中" } else { "" })
                    } else { "Android".into() };
                    ui.painter().text(card_rect.left_top() + Vec2::new(80.0, 40.0), egui::Align2::LEFT_TOP, batt_text, egui::FontId::proportional(11.0), TEXT_SUB);
                    let free_text = if self.summary.free_bytes > 0 {
                        format!("剩余 {}", fmt_bytes(self.summary.free_bytes))
                    } else { "读取存储中...".into() };
                    ui.painter().text(card_rect.left_top() + Vec2::new(54.0, 65.0), egui::Align2::LEFT_TOP, free_text, egui::FontId::proportional(11.0), TEXT_SUB);
                    if !self.sidebar_expanded {
                        ui.painter().text(card_rect.right_top() + Vec2::new(-10.0, 14.0), egui::Align2::RIGHT_TOP, "»", egui::FontId::proportional(13.0), TEXT_SUB);
                    }
                    if r.clicked() {
                        self.select_category(Category::Home);
                    }
                    ui.add_space(98.0);

                    if self.sidebar_expanded {
                        self.sidebar_item(ui, Category::Photo, "nav_photo", "图片", self.summary.photo_count);
                        self.sidebar_item(ui, Category::Music, "nav_music", "音乐", self.summary.music_count);
                        self.sidebar_item(ui, Category::Video, "nav_video", "视频", self.summary.video_count);
                        self.sidebar_item(ui, Category::File, "nav_file", "全部文件", 0);
                        self.sidebar_item(ui, Category::Download, "nav_download", "下载", 0);
                        self.sidebar_item(ui, Category::Clipboard, "nav_clipboard", "剪贴板", 0);
                    }

                    ui.add_space(10.0);
                    ui.label(RichText::new("   设备与工具").size(11.0).color(TEXT_SUB));
                    ui.add_space(4.0);
                    self.sidebar_item(ui, Category::App, "nav_apps", "应用", self.summary.app_count);
                    self.sidebar_item(ui, Category::Mirror, "nav_mirror", "实时投屏", 0);

                    let sb_max = ui.max_rect();
                    let sep_y = sb_max.bottom() - 80.0;
                    ui.painter().line_segment(
                        [Pos2::new(sb_max.left() + 12.0, sep_y), Pos2::new(sb_max.right() - 12.0, sep_y)],
                        Stroke::new(1.0, BORDER),
                    );
                    ui.painter().circle_filled(Pos2::new(sb_max.left() + 22.0, sb_max.bottom() - 60.0), 3.5, Color32::from_rgb(76, 180, 96));
                    ui.painter().text(
                        Pos2::new(sb_max.left() + 31.0, sb_max.bottom() - 60.0),
                        egui::Align2::LEFT_CENTER,
                        "手机端免安装模式",
                        egui::FontId::proportional(11.5),
                        Color32::from_rgb(70, 150, 85),
                    );
                    let disc_rect = Rect::from_min_size(
                        Pos2::new(sb_max.left() + 12.0, sb_max.bottom() - 40.0),
                        Vec2::new(sb_max.width() - 24.0, 30.0),
                    );
                    if ui.put(disc_rect, egui::Button::new(RichText::new("断开当前设备").size(12.0).color(TEXT_SUB)).corner_radius(8)).clicked() {
                        self.disconnect_current();
                    }
                } else {
                    ui.vertical_centered(|ui| {
                        ui.add_space(24.0);
                        self.icons.paint(ui, "logo", Rect::from_center_size(ui.cursor().center(), Vec2::new(56.0, 56.0)));
                        ui.add_space(64.0);
                        ui.label(RichText::new("尚未连接手机").size(14.0).color(TEXT_SUB));
                        ui.add_space(8.0);
                        ui.label(RichText::new("USB 数据线或无线 ADB\n无需安装手机端应用").size(11.5).color(TEXT_SUB));
                    });
                }
            });
    }

    fn sidebar_item(&mut self, ui: &mut egui::Ui, cat: Category, icon: &str, label: &str, count: usize) {
        let rect = Rect::from_min_size(ui.cursor().min + Vec2::new(6.0, 0.0), Vec2::new(182.0, 38.0));
        let r = ui.interact(rect, egui::Id::new(("side_item", label)), Sense::click());
        let selected = self.category == cat;
        let fill = if selected {
            ACCENT_BG
        } else if r.hovered() {
            Color32::from_rgb(233, 235, 241)
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, 9, fill);
        self.icons.paint(ui, icon, Rect::from_center_size(rect.left_center() + Vec2::new(22.0, 0.0), Vec2::new(22.0, 22.0)));
        ui.painter().text(rect.left_top() + Vec2::new(40.0, 10.5), egui::Align2::LEFT_TOP, label, egui::FontId::proportional(13.0), if selected { Color32::from_rgb(84, 56, 10) } else { Color32::from_rgb(58, 62, 70) });
        if count > 0 {
            ui.painter().text(rect.right_top() + Vec2::new(-12.0, 12.0), egui::Align2::RIGHT_TOP, &count.to_string(), egui::FontId::proportional(10.5), if selected { ACCENT_TEXT } else { TEXT_SUB });
        }
        if r.clicked() {
            self.select_category(cat);
        }
        ui.add_space(44.0);
    }

    fn draw_intro(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame { fill: BG_MAIN, ..Default::default() })
            .show(ctx, |ui| {
                let mut connect_serial: Option<String> = None;
                let mut do_connect_wifi = false;
                let mut open_usb_help = false;

                ui.vertical_centered(|ui| {
                    ui.add_space(24.0);
                    let (r_rect, _) = ui.allocate_exact_size(Vec2::new(190.0, 170.0), Sense::hover());
                    let c = r_rect.center();
                    ui.painter().circle_stroke(c, 84.0, Stroke::new(1.0, Color32::from_rgb(224, 228, 232)));
                    ui.painter().circle_stroke(c, 60.0, Stroke::new(1.0, Color32::from_rgb(212, 220, 230)));
                    self.icons.paint(ui, "logo", Rect::from_center_size(c, Vec2::new(92.0, 92.0)));

                    ui.add_space(8.0);
                    ui.label(RichText::new("请连接你的手机").size(23.0).color(TEXT_MAIN).strong());
                    ui.add_space(4.0);
                    ui.label(RichText::new("手机端无需安装任何应用：文件管理走 ADB，实时投屏走 scrcpy 协议").size(13.0).color(TEXT_SUB));
                    ui.add_space(16.0);

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("无线 ADB:").size(13.0).color(TEXT_MAIN));
                        ui.add(egui::TextEdit::singleline(&mut self.wifi_input).desired_width(190.0).hint_text("IP:端口，如 192.168.1.5:5555"));
                        if ui.add(egui::Button::new(RichText::new("连接").color(Color32::from_rgb(58, 40, 4)).strong()).fill(ACCENT).stroke(Stroke::NONE).corner_radius(7).min_size(Vec2::new(74.0, 30.0))).clicked() {
                            do_connect_wifi = true;
                        }
                    });

                    ui.add_space(18.0);
                    if self.devices.is_empty() {
                        ui.label(RichText::new("未检测到在线 ADB 设备。请开启手机“开发者选项 → USB 调试”后连接数据线。").size(12.0).color(TEXT_SUB));
                        ui.label(RichText::new("若刚重启过 ADB 服务，无线设备可在上方输入 IP:5555 重连（会自动记忆）。").size(12.0).color(TEXT_SUB));
                    } else {
                        for d in &self.devices {
                            let col = if d.state == "device" { Color32::from_rgb(45, 145, 75) } else { Color32::from_rgb(205, 120, 35) };
                            let txt = format!("{}     [{}]", d.display_name(), if d.state == "device" { "已授权，点击连接" } else { &d.state });
                            let btn = egui::Button::new(RichText::new(txt).size(13.0).color(col))
                                .fill(Color32::WHITE)
                                .stroke(Stroke::new(1.0, Color32::from_rgb(215, 220, 210)))
                                .min_size(Vec2::new(480.0, 38.0));
                            if ui.add_enabled(d.state == "device", btn).clicked() {
                                connect_serial = Some(d.serial.clone());
                            }
                        }
                    }
                    ui.add_space(12.0);
                    if ui.button("如何开启 USB 调试 / 无线 ADB？").clicked() {
                        open_usb_help = true;
                    }
                });

                if do_connect_wifi {
                    let addr = self.wifi_input.trim().to_string();
                    if !addr.is_empty() {
                        let addr_connect = if addr.contains(':') { addr } else { format!("{}:5555", addr) };
                        self.set_status(format!("正在连接 {}...", addr_connect));
                        let rt = self.rt.clone();
                        let cx2 = self.ctx.clone();
                        let tx = self.op_tx.clone();
                        std::thread::spawn(move || {
                            let res = rt.connect(&addr_connect).map_err(|e| e.to_string());
                            let _ = tx.send(OpMsg::ConnectResult(addr_connect, res));
                            cx2.request_repaint();
                        });
                    }
                }
                if let Some(s) = connect_serial {
                    self.select_device(&s);
                }
                if open_usb_help {
                    self.show_help = true;
                }

                let bottom_rect = ui.min_rect();
                ui.painter().text(
                    Pos2::new(bottom_rect.center().x, bottom_rect.bottom() - 30.0),
                    egui::Align2::CENTER_CENTER,
                    "不推送 AOA，不安装 HandShaker.apk；投屏仅在 /data/local/tmp 临时运行 scrcpy-server，退出自动清理。",
                    egui::FontId::proportional(12.0),
                    TEXT_SUB,
                );
            });
    }

    fn show_modals(&mut self, ctx: &egui::Context) {
        if self.show_about {
            egui::Window::new("关于 HandShaker Rust")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.horizontal(|ui| {
                        self.icons.paint(ui, "logo", Rect::from_min_size(ui.cursor().min, Vec2::new(40.0, 40.0)));
                        ui.add_space(48.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new("HandShaker Rust · 第三方实验版").size(16.0).strong());
                            ui.label(RichText::new("版本 0.4.0 · 纯 Rust 桌面实现").size(12.0).color(TEXT_SUB));
                        });
                    });
                    ui.separator();
                    ui.label("界面与交互逻辑参考 HandShaker（锤子手机管理软件），但底层完全重写：");
                    ui.label("• 文件管理：ADB shell / stat / pull / push，手机端不安装任何 APK。");
                    ui.label("• 实时投屏：scrcpy 5.2 官方 server + 自研 Rust 协议客户端与 OpenH264 解码。");
                    ui.label("• 支持鼠标触控、键盘输入、剪贴板双向同步、息屏投屏控制。");
                    ui.add_space(6.0);
                    ui.label(RichText::new("本项目为非官方开源实现，与 Smartisan/锤子科技无关。全部图标均由 scripts/generate_icons.py 原创生成，不含官方提取资源；HandShaker 名称与商标归原权利人所有。").size(11.0).color(TEXT_SUB));
                    ui.hyperlink_to("GitHub: sfxp123/handshaker-rs", "https://github.com/sfxp123/handshaker-rs");
                    ui.add_space(8.0);
                    if ui.button("确定").clicked() {
                        self.show_about = false;
                    }
                });
        }

        if self.show_help {
            egui::Window::new("连接与使用帮助")
                .collapsible(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_size(Vec2::new(520.0, 420.0))
                .show(ctx, |ui| {
                    ui.label(RichText::new("1. 为什么手机端不需要安装软件？").strong());
                    ui.label("原版 HandShaker 通过 AOA 或 ADB 安装 HandShaker.apk 传输服务。本程序完全绕过它：文件浏览、推拉、媒体库查询直接走 ADB 协议（shell + stat + pull/push），而实时画面、触控和剪贴板走 scrcpy 协议。scrcpy-server 只是一个 jar，运行时临时 push 到 /data/local/tmp，由系统自带的 app_process 启动，不属于已安装应用，结束后自动删除。");
                    ui.add_space(6.0);
                    ui.label(RichText::new("2. USB 调试与无线 ADB").strong());
                    ui.label("手机：设置 → 关于手机 → 连续点击“版本号”开启开发者选项 → 开发者选项中打开“USB 调试”。插线后在手机弹窗勾选“始终允许这台电脑”。");
                    ui.label("无线连接（例如已经开好 5555 端口的设备）：在首页输入 IP:5555 点连接；如果端口是随机配对端口，需先在开发者选项“无线调试”中配对。");
                    ui.add_space(6.0);
                    ui.label(RichText::new("3. 文件管理与拖拽").strong());
                    ui.label("双击文件夹进入，双击文件自动提取到电脑缓存并用系统默认程序打开。空白处拖动可框选；Shift+点击区间多选；Ctrl+点击切换多选；Ctrl+A 全选当前视图；选中后按 Del 弹出删除确认（Enter 确认 / Esc 取消），Esc 清空选择。把电脑里的文件直接拖进窗口即可上传到当前目录。");
                    ui.add_space(6.0);
                    ui.label(RichText::new("3.5 多设备同时连接与窗口缩放").strong());
                    ui.label("USB 和多台无线 ADB 手机可同时在线保持连接。点击顶部标题栏中间的设备胶囊即可一键切换手机；每台手机的浏览目录、媒体列表与勾选状态独立记忆，正在投屏时切换会自动把投屏切到新手机。窗口四边和四角可拖动调整大小，Ctrl+滚轮可整体缩放界面。");
                    ui.add_space(6.0);
                    ui.label(RichText::new("4. 投屏操作").strong());
                    ui.label("左键点击/拖动 = 手指触控，滚轮 = 滚动，右键 = 返回；手机返回/主页/多任务按钮在工具栏。支持点亮/熄灭手机屏幕（适合屏幕损坏设备黑屏操控）。");
                    if ui.button("知道了").clicked() {
                        self.show_help = false;
                    }
                });
        }

        if self.show_settings {
            egui::Window::new("通用与投屏设置")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.label(RichText::new("实时投屏默认参数（下次启动投屏生效）").strong());
                    ui.horizontal(|ui| {
                        ui.label("画质档位:");
                        for (i, label) in ["流畅 720p/30fps", "均衡 1080p/60fps", "高清 1920p/60fps"].iter().enumerate() {
                            if ui.radio_value(&mut self.mirror_preset, i, *label).clicked() {}
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("视频码率:");
                        ui.add(egui::Slider::new(&mut self.mirror_bitrate_mbps, 2.0..=32.0).suffix(" Mbps"));
                    });
                    ui.checkbox(&mut self.mirror_audio, "启用手机声音同步（scrcpy raw PCM 48kHz，适合局域网低延迟）");
                    ui.checkbox(&mut self.mirror_stay_awake, "投屏期间保持设备唤醒 (stay_awake)");
                    ui.checkbox(&mut self.mirror_clipboard_sync, "手机剪贴板自动同步到 Windows 剪贴板");
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("界面整体缩放:");
                        ui.add(egui::Slider::new(&mut self.ui_zoom, 0.8..=1.6).show_value(true).custom_formatter(|v, _| format!("{}%", (v * 100.0).round() as i32)));
                        if ui.button("100%").clicked() {
                            self.ui_zoom = 1.0;
                        }
                    });
                    let z = ((self.ui_zoom.clamp(0.8, 1.6)) * 100.0).round() / 100.0;
                    if (z - ctx.zoom_factor()).abs() > 0.001 {
                        self.ui_zoom = z;
                        ctx.set_zoom_factor(z);
                    }
                    ui.label(RichText::new("提示：也可直接按 Ctrl + 鼠标滚轮缩放，Ctrl + 0 恢复 100%；拖动窗口四边/四角可调整窗口大小").size(11.0).color(TEXT_SUB));
                    ui.separator();
                    if ui.button("清空缩略图缓存").clicked() {
                        self.thumbs.clear_memory();
                        self.toast("已清空缩略图缓存");
                    }
                    ui.horizontal(|ui| {
                        if ui.button("关于本程序").clicked() {
                            self.show_about = true;
                        }
                        if ui.button("关闭").clicked() {
                            self.show_settings = false;
                        }
                    });
                });
        }

        if let Some(mut dlg) = self.input_dialog.take() {
            let mut keep = true;
            let mut submit = false;
            egui::Window::new(&dlg.title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        keep = false;
                    }
                    ui.set_width(360.0);
                    ui.label(&dlg.hint);
                    let r = ui.add(egui::TextEdit::singleline(&mut dlg.value).desired_width(330.0));
                    r.request_focus();
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                        keep = false;
                    }
                    ui.horizontal(|ui| {
                        if ui.button("确定").clicked() {
                            submit = true;
                            keep = false;
                        }
                        if ui.button("取消").clicked() {
                            keep = false;
                        }
                    });
                });
            if submit {
                self.run_input_action(dlg.action, dlg.value.trim().to_string());
            } else if keep {
                self.input_dialog = Some(dlg);
            }
        }

        self.preview_modal_ui(ctx);
        self.video_preview_modal_ui(ctx);
        self.confirm_dialog_ui(ctx);
    }



    fn confirm_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(dlg) = self.confirm_dialog.take() else { return };
        let mut keep = true;
        let mut confirmed = false;
        egui::Window::new(&dlg.title)
            .id(egui::Id::new("confirm_dialog_win"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
                if esc {
                    keep = false;
                } else if enter {
                    confirmed = true;
                    keep = false;
                }
                ui.set_width(380.0);
                ui.label(&dlg.body);
                ui.add_space(12.0);
                let is_delete = matches!(dlg.action, ConfirmAction::DeleteFiles(_));
                let bw = ui.available_width();
                ui.allocate_ui_with_layout(Vec2::new(bw, 34.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let confirm_btn = if is_delete {
                        egui::Button::new(RichText::new(&dlg.confirm_label).color(Color32::WHITE).strong())
                            .fill(Color32::from_rgb(214, 84, 74))
                            .stroke(Stroke::NONE)
                            .min_size(Vec2::new(76.0, 32.0))
                    } else {
                        egui::Button::new(&dlg.confirm_label).min_size(Vec2::new(76.0, 32.0))
                    };
                    if ui.add(confirm_btn).clicked() {
                        confirmed = true;
                        keep = false;
                    }
                    if ui.add(egui::Button::new("取消").min_size(Vec2::new(68.0, 32.0))).clicked() {
                        keep = false;
                    }
                });
            });
        if confirmed {
            match dlg.action {
                ConfirmAction::DeleteFiles(files) => self.execute_delete_files(files),
                ConfirmAction::UninstallApp(pkg) => {
                    let Some(serial) = self.selected_serial.clone() else { return };
                    let rt = self.rt.clone();
                    let cx = self.ctx.clone();
                    let tx = self.op_tx.clone();
                    let gen = self.device_gen;
                    std::thread::spawn(move || {
                        let ok = rt.shell_str(&serial, &format!("pm uninstall {} 2>&1", adb::sh_quote(&pkg))).map(|s| !s.contains("Failure")).unwrap_or(false);
                        let _ = tx.send(OpMsg::MutateDone(gen, if ok { format!("已卸载 {}", pkg) } else { format!("卸载 {} 失败", pkg) }, ok));
                        cx.request_repaint();
                    });
                }
            }
        } else if keep {
            self.confirm_dialog = Some(dlg);
        }
    }

    fn run_input_action(&mut self, action: InputAction, value: String) {
        if value.is_empty() || value.contains('/') || value.contains('\\') {
            self.toast("名称不能为空，也不能包含斜杠");
            return;
        }
        let Some(serial) = self.selected_serial.clone() else { return };
        let rt = self.rt.clone();
        let tx = self.op_tx.clone();
        let cx = self.ctx.clone();
        let gen = self.device_gen;
        match action {
            InputAction::NewFolder(dir) => {
                let target = join_remote(&dir, &value);
                std::thread::spawn(move || {
                    let ok = rt.shell_raw(&serial, &format!("mkdir -p {}", adb::sh_quote(&target))).is_ok();
                    let _ = tx.send(OpMsg::MutateDone(gen, "新建文件夹完成".into(), ok));
                    cx.request_repaint();
                });
            }
            InputAction::Rename(file) => {
                let target = join_remote(&parent_remote(&file.path), &value);
                let old = file.path.clone();
                std::thread::spawn(move || {
                    let ok = rt.shell_raw(&serial, &format!("mv {} {} 2>/dev/null", adb::sh_quote(&old), adb::sh_quote(&target))).is_ok();
                    let _ = tx.send(OpMsg::MutateDone(gen, format!("已重命名为 {}", value), ok));
                    cx.request_repaint();
                });
            }
        }
    }

    fn preview_modal_ui(&mut self, ctx: &egui::Context) {
        if self.preview_photo.is_none() {
            return;
        }
        let mut close = false;
        let mut prev = false;
        let mut next = false;
        let tex_id = self.preview_photo.as_ref().and_then(|p| p.texture.as_ref().map(|t| (t.id(), t.size_vec2())));
        let info = self.preview_photo.as_ref().map(|p| (p.path.clone(), p.index + 1, p.paths.len(), p.loading, p.error.clone())).unwrap();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
            prev = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
            next = true;
        }

        let short_name = info.0.rsplit('/').next().unwrap_or(&info.0).to_string();
        egui::Window::new("预览大图")
            .title_bar(false)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(960.0, 740.0))
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(Color32::WHITE)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(226, 229, 235)))
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(16, 14)),
            )
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(32.0);
                    ui.label(RichText::new(&short_name).size(14.5).color(TEXT_MAIN).strong());
                    ui.label(RichText::new(format!("{}/{}", info.1, info.2)).size(12.5).color(ACCENT_TEXT).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("关闭 Esc").clicked() { close = true; }
                        if ui.button("导出到电脑").clicked() {
                            let f = self.photos.iter().find(|f| f.path == info.0).cloned();
                            if let Some(f) = f { self.export_files(vec![f]); }
                        }
                        if ui.button("下一张 ›").clicked() { next = true; }
                        if ui.button("‹ 上一张").clicked() { prev = true; }
                    });
                });
                ui.add_space(8.0);
                let avail = (ui.available_size() - Vec2::new(0.0, 22.0)).max(Vec2::new(240.0, 200.0));
                let (rect, _) = ui.allocate_exact_size(avail, Sense::hover());
                ui.painter().rect_filled(rect, 10, Color32::from_rgb(22, 23, 27));
                let pad = rect.shrink(10.0);
                if let Some((id, sz)) = tex_id {
                    let scale = (pad.width() / sz.x).min(pad.height() / sz.y);
                    let dst = Rect::from_center_size(pad.center(), sz * scale);
                    ui.painter().image(id, dst, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                } else if info.3 {
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "正在从手机加载原图...", egui::FontId::proportional(14.0), Color32::from_rgb(225, 228, 236));
                } else if let Some(e) = info.4 {
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, e, egui::FontId::proportional(13.0), Color32::from_rgb(255, 160, 120));
                }
                ui.allocate_rect(Rect::from_min_size(rect.left_bottom() + Vec2::new(0.0, 4.0), Vec2::new(rect.width(), 16.0)), Sense::hover());
                ui.painter().text(Pos2::new(rect.center().x, rect.bottom() + 12.0), egui::Align2::CENTER_CENTER, "← / → 方向键切换 · Esc 关闭 · 点击上方按钮导出原图", egui::FontId::proportional(11.0), TEXT_SUB);
            });

        if prev {
            if let Some(p) = self.preview_photo.as_mut() {
                p.index = if p.index == 0 { p.paths.len() - 1 } else { p.index - 1 };
                self.load_preview_current();
            }
        }
        if next {
            if let Some(p) = self.preview_photo.as_mut() {
                p.index = (p.index + 1) % p.paths.len();
                self.load_preview_current();
            }
        }
        if close {
            self.preview_photo = None;
        }
    }

    pub fn run_input_dialog_new_folder(&mut self, dir: &str) {
        self.input_dialog = Some(InputDialog {
            title: "新建文件夹".into(),
            hint: "请输入文件夹名称：".into(),
            value: "新建文件夹".into(),
            action: InputAction::NewFolder(dir.to_string()),
        });
    }

    pub fn run_input_dialog_rename(&mut self, file: &RemoteFile) {
        self.input_dialog = Some(InputDialog {
            title: "重命名".into(),
            hint: format!("将 “{}” 重命名为：", file.name),
            value: file.name.clone(),
            action: InputAction::Rename(file.clone()),
        });
    }

    fn draw_device_switcher_popup(&mut self, ctx: &egui::Context) {
        if !self.device_switcher_open {
            return;
        }
        let Some(cur_ser) = self.serial().map(|s| s.to_string()) else {
            self.device_switcher_open = false;
            return;
        };
        let pos = if self.switcher_anchor_rect.width() > 10.0 {
            Pos2::new((self.switcher_anchor_rect.center().x - 152.0).max(12.0), self.switcher_anchor_rect.bottom() + 6.0)
        } else {
            Pos2::new(230.0, 50.0)
        };
        let devs = self.devices.clone();
        let mut wifi_txt = self.wifi_input.clone();
        let mut switch_target: Option<String> = None;
        let mut connect_wifi = false;

        let win = egui::Window::new("device_switcher_win")
            .id(egui::Id::new("device_switcher_win"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(pos)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(Color32::WHITE)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(216, 221, 230)))
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(14, 12)),
            )
            .show(ctx, |ui| {
                ui.set_width(300.0);
                ui.label(RichText::new("多设备同时连接 · 一键切换").size(14.0).strong().color(TEXT_MAIN));
                ui.label(RichText::new("USB 与无线 ADB 手机会同时保持在线，切换不会断开其他设备").size(11.0).color(TEXT_SUB));
                ui.add_space(6.0);

                egui::ScrollArea::vertical().max_height(230.0).auto_shrink([false, false]).show(ui, |ui| {
                    if devs.is_empty() {
                        ui.label(RichText::new("正在扫描 ADB 设备...").size(12.0).color(TEXT_SUB));
                    }
                    for d in &devs {
                        if d.state != "device" {
                            ui.label(RichText::new(format!("{} [{}] 需在手机上确认授权", d.serial, d.state)).size(11.5).color(Color32::from_rgb(205, 120, 35)));
                            ui.add_space(4.0);
                            continue;
                        }
                        let is_cur = d.serial == cur_ser;
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(300.0, 52.0), Sense::click());
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(rect, 9, if is_cur { ACCENT_BG } else if resp.hovered() { Color32::from_rgb(244, 246, 250) } else { Color32::from_rgb(250, 251, 253) });
                        ui.painter().rect_stroke(rect, 9, Stroke::new(1.0, if is_cur { Color32::from_rgb(245, 204, 120) } else { Color32::from_rgb(232, 235, 240) }), egui::StrokeKind::Inside);
                        ui.painter().circle_filled(Pos2::new(rect.left() + 16.0, rect.top() + 17.0), 4.0, Color32::from_rgb(76, 180, 96));
                        let model_name = if d.model.is_empty() { "Android 设备".to_string() } else { d.model.clone() };
                        ui.painter().text(Pos2::new(rect.left() + 26.0, rect.top() + 10.0), egui::Align2::LEFT_TOP, model_name, egui::FontId::proportional(13.0), TEXT_MAIN);
                        ui.painter().text(Pos2::new(rect.left() + 26.0, rect.top() + 30.0), egui::Align2::LEFT_TOP, &d.serial, egui::FontId::proportional(11.0), TEXT_SUB);
                        let tag = if is_cur { "当前设备" } else { "切换 ›" };
                        ui.painter().text(Pos2::new(rect.right() - 12.0, rect.center().y), egui::Align2::RIGHT_CENTER, tag, egui::FontId::proportional(12.0), if is_cur { ACCENT_TEXT } else { TEXT_MAIN });
                        if resp.clicked() && !is_cur {
                            switch_target = Some(d.serial.clone());
                        }
                        ui.add_space(6.0);
                    }
                });

                ui.add_space(4.0);
                ui.separator();
                ui.label(RichText::new("添加另一台无线手机（其他设备保持在线）").size(11.0).color(TEXT_SUB));
                ui.horizontal(|ui| {
                    let te = ui.add(egui::TextEdit::singleline(&mut wifi_txt).desired_width(206.0).hint_text("IP:端口，如 192.168.1.8:5555"));
                    if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        connect_wifi = true;
                    }
                    if ui.add(egui::Button::new(RichText::new("连接").color(Color32::from_rgb(58, 40, 4)).strong()).fill(ACCENT).stroke(Stroke::NONE).corner_radius(7).min_size(Vec2::new(64.0, 28.0))).clicked() {
                        connect_wifi = true;
                    }
                });
            });

        self.wifi_input = wifi_txt.clone();
        let outer_rect = win.map(|w| w.response.rect.expand(14.0)).unwrap_or(Rect::NOTHING);
        let clicked_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().map(|p| !outer_rect.contains(p) && !self.switcher_anchor_rect.contains(p)).unwrap_or(false)
        });
        if clicked_outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.device_switcher_open = false;
        }
        if let Some(s) = switch_target {
            self.switch_device_to(&s);
        }
        if connect_wifi {
            let addr = wifi_txt.trim().to_string();
            if !addr.is_empty() {
                let addr_connect = if addr.contains(':') { addr } else { format!("{}:5555", addr) };
                self.set_status(format!("正在连接无线设备 {}...", addr_connect));
                self.device_switcher_open = false;
                let rt = self.rt.clone();
                let cx = self.ctx.clone();
                let tx = self.op_tx.clone();
                std::thread::spawn(move || {
                    let res = rt.connect(&addr_connect).map_err(|e| e.to_string());
                    let _ = tx.send(OpMsg::ConnectResult(addr_connect, res));
                    cx.request_repaint();
                });
            } else {
                self.toast("请输入无线手机的 IP:端口");
            }
        }
    }

    fn run_frame(&mut self, ctx: &egui::Context) {
        self.drain_background();
        self.handle_global_shortcuts(ctx);
        if self.auto_mirror_requested && self.selected_serial.is_some() && self.mirror_state == crate::app::MirrorState::Stopped {
            self.auto_mirror_requested = false;
            self.start_mirror(true);
        }
        self.handle_dropped_files(ctx);
        if let Some(until) = self.status_until {
            if Instant::now() > until {
                self.status_message.clear();
                self.status_until = None;
            }
        }

        self.draw_title_bar(ctx);
        self.draw_status_bar(ctx);
        self.draw_sidebar(ctx);

        if self.selected_serial.is_none() {
            self.draw_intro(ctx);
        } else {
            egui::CentralPanel::default().frame(egui::Frame { fill: BG_MAIN, inner_margin: egui::Margin::symmetric(14, 10), ..Default::default() }).show(ctx, |ui| match self.category {
                Category::Home => self.render_home(ui),
                Category::Photo => self.render_photos(ui),
                Category::Music => self.render_music(ui),
                Category::Video => self.render_videos(ui),
                Category::File | Category::Download => self.render_files(ui),
                Category::App => self.render_apps(ui),
                Category::Clipboard => self.render_clipboard(ui),
                Category::Mirror => self.render_mirror(ui),
            });
        }

        self.show_modals(ctx);
        self.draw_device_switcher_popup(ctx);
        self.handle_window_resize(ctx);

        let busy = self.mirror_state != MirrorState::Stopped
            || self.marquee.is_some()
            || self.file_loading
            || self.summary_loading
            || self.loading_photos
            || self.loading_videos
            || self.loading_music
            || self.loading_apps
            || self.transfer_progress.is_some();
        ctx.request_repaint_after(if busy { Duration::from_millis(50) } else { Duration::from_millis(500) });
    }
}

impl eframe::App for HandShakerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.run_frame(ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string("wifi_addr", self.wifi_input.clone());
        storage.set_string("mirror_preset", self.mirror_preset.to_string());
        storage.set_string("ui_zoom", self.ui_zoom.to_string());
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_mirror();
    }
}

pub fn format_ext_badge(file: &RemoteFile) -> String {
    let e = file.extension().to_uppercase();
    if e.is_empty() { "FILE".into() } else { e }
}

pub fn thumbnail_cache_key(file: &RemoteFile) -> String {
    key_for(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_cache_keeps_per_phone_browsing_isolated() {
        let mut map: HashMap<String, DeviceCache> = HashMap::new();
        let mut sel_a = HashSet::new();
        sel_a.insert("/sdcard/DCIM/a.jpg".to_string());
        map.insert(
            "phoneA".into(),
            DeviceCache { file_path: "/sdcard/DCIM".into(), category: Category::File, selected_files: sel_a, ..Default::default() },
        );
        map.insert(
            "phoneB".into(),
            DeviceCache { file_path: "/sdcard/Movies".into(), category: Category::Video, ..Default::default() },
        );
        let a = map.remove("phoneA").unwrap();
        assert_eq!(a.file_path, "/sdcard/DCIM");
        assert_eq!(a.category, Category::File);
        assert!(a.selected_files.contains("/sdcard/DCIM/a.jpg"));
        assert_eq!(map.get("phoneB").unwrap().file_path, "/sdcard/Movies");
        assert_eq!(map.get("phoneB").unwrap().category, Category::Video);
    }
}

#[allow(dead_code)]
fn _unused(_: &SortBy, _: &str) {}
