use crate::app::HandShakerApp;
use crate::model::{fmt_bytes, Category};
use crate::views::{small_action_button, TEXT_MAIN, TEXT_SUB};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};

impl HandShakerApp {
    pub fn render_home(&mut self, ui: &mut egui::Ui) {
        let model = if self.summary.model.is_empty() { "Android 手机".to_string() } else { self.summary.model.clone() };
        let sub = format!(
            "{} {} · API {} · {}",
            self.summary.brand, self.summary.android_release, self.summary.sdk, self.summary.serial
        );
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(&model).size(20.0).color(TEXT_MAIN).strong());
                ui.label(RichText::new(sub).size(12.0).color(TEXT_SUB));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if small_action_button(ui, "刷新全部内容", true).clicked() {
                    let serial = self.summary.serial.clone();
                    self.select_device_refresh(serial);
                }
                if self.summary_loading || self.loading_photos {
                    ui.label(RichText::new("正在为你准备手机中的内容...").size(12.0).color(TEXT_SUB));
                }
            });
        });
        ui.add_space(12.0);

        // Storage profile card (StorageProfileView in original)
        egui::Frame::default()
            .fill(Color32::WHITE)
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(16, 14))
            .stroke(Stroke::new(1.0, Color32::from_rgb(232, 232, 226)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("手机存储").size(14.0).strong().color(TEXT_MAIN));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.summary.battery_level >= 0 {
                            ui.label(RichText::new(format!("电量 {}%{}", self.summary.battery_level, if self.summary.charging { "（充电中）" } else { "" })).size(12.0).color(TEXT_SUB));
                        }
                        ui.label(RichText::new(format!("可用 {} / {}", fmt_bytes(self.summary.free_bytes), fmt_bytes(self.summary.total_bytes))).size(12.5).color(TEXT_MAIN));
                    });
                });
                ui.add_space(10.0);
                let total = self.summary.total_bytes.max(1) as f32;
                let media_pv = self.summary.photo_bytes + self.summary.video_bytes;
                let audio_b = self.summary.music_bytes;
                let other_used = self.summary.used_bytes.saturating_sub(media_pv + audio_b);
                let free = self.summary.free_bytes;
                let segments = [
                    ("图片和视频", media_pv, Color32::from_rgb(244, 188, 42)),
                    ("音乐", audio_b, Color32::from_rgb(230, 98, 86)),
                    ("应用及其他", other_used, Color32::from_rgb(130, 178, 72)),
                    ("剩余空间", free, Color32::from_rgb(226, 226, 222)),
                ];
                let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover());
                ui.painter().rect_filled(bar_rect, 5, Color32::from_rgb(232, 232, 226));
                let mut x = bar_rect.left();
                for (i, (_lbl, bytes, col)) in segments.iter().enumerate() {
                    let w = (*bytes as f32 / total) * bar_rect.width();
                    if w > 0.5 {
                        let r = Rect::from_min_max(Pos2::new(x, bar_rect.top()), Pos2::new((x + w).min(bar_rect.right()), bar_rect.bottom()));
                        ui.painter().rect_filled(r, if i == 0 { 0 } else { 0 }, *col);
                        x += w;
                    }
                }
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    for (label, bytes, col) in &segments {
                        let sq = ui.allocate_space(Vec2::new(12.0, 12.0)).1;
                        ui.painter().rect_filled(sq, 2, *col);
                        ui.label(RichText::new(format!("{} {}   ", label, fmt_bytes(*bytes))).size(12.0).color(TEXT_SUB));
                    }
                });
            });

        ui.add_space(16.0);

        let tiles: [(&str, &str, Category, String); 8] = [
            ("big_photo", "图片", Category::Photo, format!("{} 张", self.summary.photo_count)),
            ("big_music", "音乐", Category::Music, format!("{} 首", self.summary.music_count)),
            ("big_video", "视频", Category::Video, format!("{} 个", self.summary.video_count)),
            ("big_file", "全部文件", Category::File, "浏览内部存储".into()),
            ("big_download", "下载", Category::Download, "Download 文件夹".into()),
            ("big_apps", "应用", Category::App, format!("{} 个第三方应用", self.summary.app_count)),
            ("big_clipboard", "剪贴板", Category::Clipboard, "双向同步文本".into()),
            ("big_mirror", "实时投屏", Category::Mirror, "scrcpy · 可操控".into()),
        ];

        let avail_w = ui.available_width();
        let cols = ((avail_w / 205.0).floor() as usize).clamp(2, 6);
        let card_w = (avail_w - (cols as f32 - 1.0) * 12.0) / cols as f32;
        let card_h = 150.0;

        for chunk in tiles.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for (icon, title, cat, subtitle) in chunk {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                    let painter = ui.painter();
                    painter.rect_filled(
                        rect,
                        8,
                        if resp.hovered() { Color32::from_rgb(255, 255, 252) } else { Color32::WHITE },
                    );
                    painter.rect_stroke(
                        rect,
                        8,
                        Stroke::new(1.0, if resp.hovered() { Color32::from_rgb(130, 180, 232) } else { Color32::from_rgb(232, 232, 226) }),
                        egui::StrokeKind::Inside,
                    );
                    let icon_rect = Rect::from_center_size(rect.center_top() + Vec2::new(0.0, 46.0), Vec2::new(64.0, 64.0));
                    self.icons.paint(ui, icon, icon_rect);
                    painter.text(
                        Pos2::new(rect.center().x, rect.bottom() - 54.0),
                        egui::Align2::CENTER_CENTER,
                        *title,
                        egui::FontId::proportional(14.5),
                        TEXT_MAIN,
                    );
                    painter.text(
                        Pos2::new(rect.center().x, rect.bottom() - 28.0),
                        egui::Align2::CENTER_CENTER,
                        subtitle,
                        egui::FontId::proportional(11.5),
                        TEXT_SUB,
                    );
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        if *cat == Category::Mirror {
                            self.start_mirror(true);
                        } else {
                            self.select_category(*cat);
                        }
                    }
                }
            });
            ui.add_space(12.0);
        }
    }

    fn select_device_refresh(&mut self, serial: String) {
        // Full refresh: discard cached snapshot for this serial and reload from scratch.
        self.device_cache.remove(&serial);
        self.selected_serial = None;
        self.select_device(&serial);
    }
}
