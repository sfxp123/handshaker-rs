use crate::adb::Runtime;
use crate::model::RemoteFile;
use crossbeam_channel::{unbounded, Receiver, Sender};
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

macro_rules! icon_assets {
    ($($key:literal => $file:literal),* $(,)?) => {
        const ICON_FILES: &[(&str, &[u8])] = &[
            $(($key, include_bytes!(concat!("../assets/icons/", $file)))),*
        ];
    };
}

icon_assets!(
    "logo" => "logo.png",
    "nav_photo" => "nav_photo.png",
    "nav_music" => "nav_music.png",
    "nav_video" => "nav_video.png",
    "nav_file" => "nav_file.png",
    "nav_download" => "nav_download.png",
    "nav_clipboard" => "nav_clipboard.png",
    "nav_local" => "nav_local.png",
    "nav_pill" => "nav_pill.png",
    "nav_mirror" => "nav_mirror.png",
    "nav_apps" => "nav_apps.png",
    "big_photo" => "big_photo.png",
    "big_music" => "big_music.png",
    "big_video" => "big_video.png",
    "big_file" => "big_file.png",
    "big_download" => "big_download.png",
    "big_clipboard" => "big_clipboard.png",
    "big_local" => "big_local.png",
    "big_pill" => "big_pill.png",
    "big_mirror" => "big_mirror.png",
    "big_apps" => "big_apps.png",
    "folder" => "folder.png",
    "folder_camera" => "folder_camera.png",
    "folder_photo" => "folder_photo.png",
    "folder_download" => "folder_download.png",
    "folder_music" => "folder_music.png",
    "icon_video" => "icon_video.png",
    "phone" => "phone_generic.png",
    "wifi" => "wifi.png",
    "battery_full" => "battery_full.png",
    "battery_mid" => "battery_mid.png",
    "battery_low" => "battery_low.png",
);

pub struct IconBank {
    map: HashMap<String, TextureHandle>,
}

impl IconBank {
    pub fn load(ctx: &egui::Context) -> Self {
        let mut map = HashMap::new();
        for (key, bytes) in ICON_FILES {
            if let Ok(img) = image::load_from_memory(bytes) {
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                let ci = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
                map.insert(key.to_string(), ctx.load_texture(format!("icon_{}", key), ci, TextureOptions::LINEAR));
            }
        }
        Self { map }
    }

    pub fn tex(&self, key: &str) -> Option<TextureHandle> {
        self.map.get(key).cloned()
    }

    pub fn paint(&self, ui: &egui::Ui, key: &str, rect: egui::Rect) {
        if let Some(t) = self.map.get(key) {
            ui.painter().image(
                t.id(),
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
    }

    pub fn battery_key(&self, level: i32) -> &'static str {
        if level < 0 {
            "battery_full"
        } else if level <= 20 {
            "battery_low"
        } else if level <= 55 {
            "battery_mid"
        } else {
            "battery_full"
        }
    }
}

pub fn key_for(file: &RemoteFile) -> String {
    format!("{}|{}|{}", file.path, file.size, file.mtime_secs)
}

pub fn is_thumb_decodable(file: &RemoteFile) -> bool {
    matches!(file.extension().as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp")
}

pub fn make_square_rounded_thumb(img: &image::DynamicImage, side: u32, radius: u32) -> image::RgbaImage {
    let (w, h) = (img.width(), img.height());
    let s = w.min(h).max(1);
    let x0 = (w - s) / 2;
    let y0 = (h - s) / 2;
    let sq = image::imageops::crop_imm(img, x0, y0, s, s).to_image();
    let mut rgba = image::imageops::resize(&sq, side, side, image::imageops::FilterType::Lanczos3);
    let r = (radius.min(side / 2)) as f32;
    let lim = side as f32 - r;
    for y in 0..side {
        for x in 0..side {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let dx = (r - px).max(px - lim).max(0.0);
            let dy = (r - py).max(py - lim).max(0.0);
            let dist = (dx * dx + dy * dy).sqrt();
            let cov = (r - dist).clamp(0.0, 1.0);
            let p = rgba.get_pixel_mut(x, y);
            p.0[3] = (p.0[3] as f32 * cov).round() as u8;
        }
    }
    rgba
}

struct Job {
    key: String,
    path: String,
    serial: String,
    gen: u64,
}

pub struct ThumbManager {
    cache: HashMap<String, TextureHandle>,
    in_flight: Arc<Mutex<HashSet<String>>>,
    failed: Arc<Mutex<HashSet<String>>>,
    job_tx: Sender<Job>,
    res_rx: Receiver<(String, usize, usize, Vec<u8>)>,
    cache_dir: std::path::PathBuf,
    gen: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl ThumbManager {
    pub fn new(ctx: &egui::Context, rt: &Runtime) -> Self {
        let (job_tx, job_rx) = unbounded::<Job>();
        let (res_tx, res_rx) = unbounded::<(String, usize, usize, Vec<u8>)>();
        let in_flight: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
        let failed: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
        let gen = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(1));
        let disk_cache = rt.cache_dir().join("thumbs_v2");
        let _ = std::fs::create_dir_all(&disk_cache);

        for _ in 0..3 {
            let rx = job_rx.clone();
            let tx = res_tx.clone();
            let inflight = in_flight.clone();
            let failed = failed.clone();
            let gen_flag = gen.clone();
            let dcache = disk_cache.clone();
            let cx = ctx.clone();
            let rt_clone = rt.clone();
            std::thread::spawn(move || {
                while let Ok(job) = rx.recv() {
                    if job.gen != gen_flag.load(std::sync::atomic::Ordering::Relaxed) {
                        inflight.lock().unwrap_or_else(|e| e.into_inner()).remove(&job.key);
                        continue;
                    }
                    // Simple deterministic disk cache filename
                    let hash = fnv_hash(&job.key);
                    let cache_file = dcache.join(format!("{:016x}.png", hash));
                    let decoded = if let Ok(bytes) = std::fs::read(&cache_file) {
                        image::load_from_memory(&bytes).ok()
                    } else {
                        None
                    };
                    let decoded = match decoded {
                        Some(img) => Some(img),
                        None => {
                            if let Ok(bytes) = rt_clone.pull_bytes(&job.serial, &job.path) {
                                if bytes.len() <= 40 * 1024 * 1024 {
                                    if let Ok(img) = image::load_from_memory(&bytes) {
                                        let thumb = image::DynamicImage::ImageRgba8(make_square_rounded_thumb(&img, 256, 20));
                                        if let Ok(mut f) = std::fs::File::create(&cache_file) {
                                            let _ = thumb.write_to(&mut std::io::BufWriter::new(&mut f), image::ImageFormat::Png);
                                        }
                                        Some(thumb)
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        }
                    };
                    if let Some(img) = decoded {
                        let rgba = img.to_rgba8();
                        let (w, h) = rgba.dimensions();
                        if tx.send((job.key.clone(), w as usize, h as usize, rgba.into_raw())).is_ok() {
                            cx.request_repaint();
                            continue;
                        }
                    }
                    failed.lock().unwrap_or_else(|e| e.into_inner()).insert(job.key.clone());
                    inflight.lock().unwrap_or_else(|e| e.into_inner()).remove(&job.key);
                }
            });
        }

        Self {
            cache: HashMap::new(),
            in_flight,
            failed,
            job_tx,
            res_rx,
            cache_dir: disk_cache,
            gen,
        }
    }

    pub fn cancel_pending(&self) {
        self.gen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn drain(&mut self, ctx: &egui::Context) {
        for _ in 0..24 {
            match self.res_rx.try_recv() {
                Ok((key, w, h, rgba)) => {
                    if self.cache.len() > 1200 {
                        self.cache.clear();
                    }
                    let ci = ColorImage::from_rgba_unmultiplied([w, h], &rgba);
                    let tex = ctx.load_texture(&key, ci, TextureOptions::LINEAR);
                    self.cache.insert(key.clone(), tex);
                    self.in_flight.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
                }
                Err(_) => break,
            }
        }
    }

    pub fn get(&mut self, _ctx: &egui::Context, rt: &Runtime, serial: &str, file: &RemoteFile) -> Option<TextureHandle> {
        let key = format!("{}|{}", serial, key_for(file));
        if let Some(t) = self.cache.get(&key) {
            return Some(t.clone());
        }
        if !is_thumb_decodable(file) {
            return None;
        }
        {
            let mut inflight = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
            let failed = self.failed.lock().unwrap_or_else(|e| e.into_inner());
            if inflight.contains(&key) || failed.contains(&key) {
                return None;
            }
            inflight.insert(key.clone());
        }
        let _ = self.job_tx.send(Job {
            key,
            path: file.path.clone(),
            serial: serial.to_string(),
            gen: self.gen.load(std::sync::atomic::Ordering::Relaxed),
        });
        let _ = rt;
        None
    }

    pub fn clear_memory(&mut self) {
        self.cancel_pending();
        self.cache.clear();
        self.failed.lock().unwrap_or_else(|e| e.into_inner()).clear();
        if let Ok(rd) = std::fs::read_dir(&self.cache_dir) {
            for e in rd.flatten() {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

fn fnv_hash(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}
