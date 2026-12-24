use chrono::{DateTime, Local, TimeZone};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    Home,
    Photo,
    Music,
    Video,
    File,
    Download,
    App,
    Clipboard,
    Mirror,
}

#[derive(Clone, Debug)]
pub struct DeviceEntry {
    pub serial: String,
    pub state: String,
    pub model: String,
    pub product: String,
    pub is_wireless: bool,
}

impl DeviceEntry {
    pub fn display_name(&self) -> String {
        if self.model.is_empty() {
            self.serial.clone()
        } else {
            format!("{} ({})", self.model, self.serial)
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PhoneSummary {
    pub serial: String,
    pub model: String,
    pub brand: String,
    pub android_release: String,
    pub sdk: String,
    pub battery_level: i32,
    pub charging: bool,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub free_bytes: u64,
    pub photo_count: usize,
    pub photo_bytes: u64,
    pub music_count: usize,
    pub music_bytes: u64,
    pub video_count: usize,
    pub video_bytes: u64,
    pub app_count: usize,
}

#[derive(Clone, Debug)]
pub struct RemoteFile {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime_secs: i64,
    pub duration_ms: Option<u64>,
}

impl RemoteFile {
    pub fn extension(&self) -> String {
        Path::new(&self.name)
            .extension()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    }

    pub fn is_image(&self) -> bool {
        matches!(
            self.extension().as_str(),
            "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "heic" | "heif"
        )
    }

    pub fn date_string(&self) -> String {
        fmt_time(self.mtime_secs)
    }

    pub fn duration_string(&self) -> String {
        match self.duration_ms {
            Some(ms) if ms > 0 => {
                let s = ms / 1000;
                if s >= 3600 {
                    format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
                } else {
                    format!("{}:{:02}", s / 60, s % 60)
                }
            }
            _ => "-".to_string(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct AppEntry {
    pub package: String,
    pub apk_path: String,
    pub version: String,
}

#[derive(Clone, Debug)]
pub struct TransferProgress {
    pub label: String,
    pub done: usize,
    pub total: usize,
    pub current_pct: f32,
}

pub fn fmt_bytes(b: u64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const KB: f64 = 1024.0;
    let b = b as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{} B", b as u64)
    }
}

pub fn fmt_time(ts: i64) -> String {
    if ts <= 0 {
        return "-".into();
    }
    match Local.timestamp_opt(ts, 0) {
        chrono::LocalResult::Single(dt) => format_time(dt),
        _ => "-".into(),
    }
}

fn format_time(dt: DateTime<Local>) -> String {
    dt.format("%Y-%m-%d %H:%M").to_string()
}

pub fn join_remote(dir: &str, name: &str) -> String {
    let d = dir.trim_end_matches('/');
    if d.is_empty() {
        format!("/{}", name)
    } else {
        format!("{}/{}", d, name)
    }
}

pub fn parent_remote(path: &str) -> String {
    let p = path.trim_end_matches('/');
    match p.rfind('/') {
        Some(0) | None => "/sdcard".to_string(),
        Some(i) => p[..i].to_string(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SortBy {
    DateDesc,
    DateAsc,
    NameAsc,
    SizeDesc,
    SizeAsc,
}

pub fn sort_files(files: &mut [RemoteFile], sort: &SortBy) {
    match sort {
        SortBy::DateDesc => files.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(b.mtime_secs.cmp(&a.mtime_secs))),
        SortBy::DateAsc => files.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.mtime_secs.cmp(&b.mtime_secs))),
        SortBy::NameAsc => files.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))),
        SortBy::SizeDesc => files.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(b.size.cmp(&a.size))),
        SortBy::SizeAsc => files.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.size.cmp(&b.size))),
    }
}
