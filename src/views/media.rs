use crate::app::{format_ext_badge, HandShakerApp};
use crate::interaction::MarqueeStart;
use crate::model::{fmt_bytes, parent_remote, sort_files, RemoteFile, SortBy};
use crate::views::{segmented_tabs, small_action_button, ACCENT_BG, BORDER, TEXT_MAIN, TEXT_SUB};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::collections::BTreeMap;

fn filter_pool(pool: &[RemoteFile], query: &str) -> Vec<RemoteFile> {
    let q = query.trim().to_lowercase();
    pool.iter()
        .filter(|f| q.is_empty() || f.name.to_lowercase().contains(&q) || f.path.to_lowercase().contains(&q))
        .cloned()
        .collect()
}

fn sort_combo(ui: &mut egui::Ui, sort_by: &mut SortBy, pool: &mut Vec<RemoteFile>) {
    let cur = match sort_by {
        SortBy::DateDesc => "修改日期 ↓",
        SortBy::DateAsc => "修改日期 ↑",
        SortBy::NameAsc => "名称",
        SortBy::SizeDesc => "大小 ↓",
        SortBy::SizeAsc => "大小 ↑",
    };
    egui::ComboBox::from_id_salt(ui.next_auto_id())
        .selected_text(RichText::new(cur).size(12.0))
        .show_ui(ui, |ui| {
            let opts = [
                ("修改日期 ↓", SortBy::DateDesc),
                ("修改日期 ↑", SortBy::DateAsc),
                ("名称", SortBy::NameAsc),
                ("大小 ↓", SortBy::SizeDesc),
                ("大小 ↑", SortBy::SizeAsc),
            ];
            for (label, s) in opts {
                if ui.selectable_label(*sort_by == s, label).clicked() {
                    sort_files(pool, &s);
                    *sort_by = s;
                }
            }
        });
}

impl HandShakerApp {
    pub fn render_videos(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            segmented_tabs(ui, &["全部", "手机视频", "其他视频"], &mut self.video_tab, 34.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if small_action_button(ui, "刷新", true).clicked() {
                    self.spawn_load_media(crate::adb::MediaKind::Video);
                }
                sort_combo(ui, &mut self.sort_by, &mut self.videos);
            });
        });
        ui.add_space(8.0);

        let base: Vec<RemoteFile> = self.videos.iter().filter(|f| match self.video_tab {
            1 => f.path.to_lowercase().contains("/dcim/"),
            2 => !f.path.to_lowercase().contains("/dcim/"),
            _ => true,
        }).cloned().collect();
        let mut pool = filter_pool(&base, &self.search_text);
        sort_files(&mut pool, &self.sort_by);

        ui.horizontal(|ui| {
            let sel = self.selected_from(&pool);
            if small_action_button(ui, "导入视频", true).clicked() {
                if let Some(files) = rfd::FileDialog::new().add_filter("视频", &["mp4", "mkv", "mov", "avi", "flv", "webm", "ts"]).pick_files() {
                    self.import_local_files(files, "/sdcard/Movies".into());
                }
            }
            if small_action_button(ui, "导出选中", !sel.is_empty()).clicked() {
                self.export_files(sel.clone());
            }
            if small_action_button(ui, "在电脑播放", !sel.is_empty()).clicked() {
                if let Some(f) = sel.first() {
                    self.open_file_on_pc(&f.path, &f.name);
                }
            }
            if small_action_button(ui, "删除", !sel.is_empty()).clicked() {
                self.request_delete_files(sel.clone());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.search_text).desired_width(180.0).hint_text("搜索视频..."));
                ui.label(RichText::new(format!("共 {} 项", pool.len())).size(11.5).color(TEXT_SUB));
            });
        });
        ui.add_space(8.0);

        if self.loading_videos {
            ui.label("正在加载视频列表...");
            return;
        }
        self.render_media_table(ui, &pool, true);
    }

    pub fn render_music(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            segmented_tabs(ui, &["全部歌曲", "文件夹"], &mut self.music_tab, 34.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if small_action_button(ui, "刷新", true).clicked() {
                    self.spawn_load_media(crate::adb::MediaKind::Audio);
                }
            });
        });
        ui.add_space(8.0);

        if self.music_tab == 1 && self.music_folder_filter.is_none() {
            self.select_all_requested = false;
            let mut folders: BTreeMap<String, Vec<RemoteFile>> = BTreeMap::new();
            for f in &self.music {
                folders.entry(parent_remote(&f.path)).or_default().push(f.clone());
            }
            ui.label(RichText::new(format!("音乐文件夹（{} 个）", folders.len())).size(12.0).color(TEXT_SUB));
            ui.add_space(6.0);
            let items: Vec<(String, String, usize)> = folders.into_iter().map(|(k, v)| {
                let short = k.rsplit('/').next().unwrap_or(&k).to_string();
                (k, short, v.len())
            }).collect();
            let mut pick: Option<String> = None;
            egui::ScrollArea::vertical().show_rows(ui, 42.0, items.len(), |ui, range| {
                for i in range {
                    let (dir, name, n) = &items[i];
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::click());
                    ui.painter().rect_filled(rect, 4, if resp.hovered() { Color32::from_rgb(240, 244, 250) } else { Color32::WHITE });
                    self.icons.paint(ui, "folder_music", egui::Rect::from_center_size(rect.left_center() + Vec2::new(24.0, 0.0), Vec2::new(28.0, 28.0)));
                    ui.painter().text(Pos2::new(rect.left() + 46.0, rect.top() + 10.0), egui::Align2::LEFT_TOP, format!("{}   ({} 首)", name, n), egui::FontId::proportional(13.0), TEXT_MAIN);
                    ui.painter().text(Pos2::new(rect.right() - 16.0, rect.top() + 11.0), egui::Align2::RIGHT_TOP, dir, egui::FontId::proportional(11.0), TEXT_SUB);
                    if resp.clicked() {
                        pick = Some(dir.clone());
                    }
                }
            });
            if let Some(d) = pick {
                self.music_folder_filter = Some(d);
            }
            return;
        }

        let base: Vec<RemoteFile> = if let Some(dir) = &self.music_folder_filter {
            self.music.iter().filter(|f| parent_remote(&f.path) == dir.as_str()).cloned().collect()
        } else {
            self.music.clone()
        };
        let pool = filter_pool(&base, &self.search_text);

        ui.horizontal(|ui| {
            if self.music_folder_filter.is_some() {
                if small_action_button(ui, "← 返回文件夹", true).clicked() {
                    self.music_folder_filter = None;
                }
            }
            let sel = self.selected_from(&pool);
            if small_action_button(ui, "导入音乐", true).clicked() {
                if let Some(files) = rfd::FileDialog::new().add_filter("音频", &["mp3", "flac", "wav", "m4a", "ogg", "ape", "aac"]).pick_files() {
                    self.import_local_files(files, "/sdcard/Music".into());
                }
            }
            if small_action_button(ui, "导出选中", !sel.is_empty()).clicked() {
                self.export_files(sel.clone());
            }
            if small_action_button(ui, "在电脑播放", !sel.is_empty()).clicked() {
                if let Some(f) = sel.first() {
                    self.open_file_on_pc(&f.path, &f.name);
                }
            }
            if small_action_button(ui, "删除", !sel.is_empty()).clicked() {
                self.request_delete_files(sel.clone());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.search_text).desired_width(180.0).hint_text("搜索歌曲或文件夹..."));
                ui.label(RichText::new(format!("共 {} 首", pool.len())).size(11.5).color(TEXT_SUB));
            });
        });
        ui.add_space(8.0);

        if self.loading_music {
            ui.label("正在加载音乐列表...");
            return;
        }

        // Main table + HandShaker-like bottom music strip
        let strip_h = 58.0;
        let table_h = (ui.available_height() - strip_h - 10.0).max(80.0);
        ui.allocate_ui(egui::Vec2::new(ui.available_width(), table_h), |ui| {
            self.render_media_table(ui, &pool, false);
        });
        ui.add_space(6.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), strip_h), Sense::hover());
        ui.painter().rect_filled(rect, 6, Color32::from_rgb(243, 244, 240));
        ui.painter().rect_stroke(rect, 6, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
        let selected_music: Vec<&RemoteFile> = pool.iter().filter(|f| self.selected_files.contains(&f.path)).collect();
        let title = selected_music.first().map(|f| f.name.clone()).unwrap_or_else(|| "未选择歌曲".into());
        let sub = selected_music.first().map(|f| format!("{} · {} · 点击右侧按钮在电脑默认播放器中播放", format_ext_badge(f), fmt_bytes(f.size))).unwrap_or_else(|| "双击列表中的歌曲可在电脑播放（文件先传输到本地缓存）".into());
        ui.painter().text(Pos2::new(rect.left() + 18.0, rect.top() + 12.0), egui::Align2::LEFT_TOP, title, egui::FontId::proportional(13.5), TEXT_MAIN);
        ui.painter().text(Pos2::new(rect.left() + 18.0, rect.top() + 34.0), egui::Align2::LEFT_TOP, sub, egui::FontId::proportional(11.0), TEXT_SUB);
        if let Some(f) = selected_music.first() {
            let f = (*f).clone();
            let btn_r = egui::Rect::from_min_size(rect.right_top() + Vec2::new(-150.0, 13.0), Vec2::new(132.0, 32.0));
            if ui.put(btn_r, egui::Button::new("▶ 在电脑播放")).clicked() {
                self.open_file_on_pc(&f.path, &f.name);
            }
        }
    }

    fn render_media_table(&mut self, ui: &mut egui::Ui, pool: &[RemoteFile], is_video: bool) {
        if self.select_all_requested {
            self.select_all_requested = false;
            self.apply_select_all(pool);
        }
        if pool.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(60.0);
                ui.label(RichText::new("没有找到匹配的项目").size(14.0).color(TEXT_SUB));
            });
            return;
        }
        let row_h = 40.0;
        let n = pool.len();
        // Header
        let (hrect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
        ui.painter().rect_filled(hrect, 0.0, Color32::from_rgb(240, 242, 247));
        ui.painter().text(Pos2::new(hrect.left() + 36.0, hrect.top() + 5.0), egui::Align2::LEFT_TOP, "名称", egui::FontId::proportional(11.5), TEXT_SUB);
        ui.painter().text(Pos2::new(hrect.right() - 300.0, hrect.top() + 5.0), egui::Align2::LEFT_TOP, "时长", egui::FontId::proportional(11.5), TEXT_SUB);
        ui.painter().text(Pos2::new(hrect.right() - 200.0, hrect.top() + 5.0), egui::Align2::LEFT_TOP, "大小", egui::FontId::proportional(11.5), TEXT_SUB);
        ui.painter().text(Pos2::new(hrect.right() - 130.0, hrect.top() + 5.0), egui::Align2::LEFT_TOP, "修改日期", egui::FontId::proportional(11.5), TEXT_SUB);

        let avail_w = hrect.width();
        let ordered_paths: Vec<String> = pool.iter().map(|f| f.path.clone()).collect();
        let mut open_file: Option<(String, String)> = None;
        let mut export_files: Vec<RemoteFile> = Vec::new();
        let mut delete_files: Vec<RemoteFile> = Vec::new();
        let mut all_rects: Vec<(String, Rect)> = Vec::with_capacity(n);

        let view_rect = egui::ScrollArea::vertical().auto_shrink([false, false]).show_viewport(ui, |ui, viewport| {
            let origin = ui.cursor().min;
            let total_h = n as f32 * row_h;
            for (i, f) in pool.iter().enumerate() {
                all_rects.push((
                    f.path.clone(),
                    Rect::from_min_size(Pos2::new(origin.x, origin.y + i as f32 * row_h), Vec2::new(avail_w, row_h - 2.0)),
                ));
            }
            let view_top = viewport.min.y;
            let view_bottom = viewport.max.y;
            for i in 0..n {
                let top_local = i as f32 * row_h;
                if top_local + row_h < view_top || top_local > view_bottom {
                    continue;
                }
                let f = &pool[i];
                let rect = all_rects[i].1;
                let sel = self.selected_files.contains(&f.path);
                let wid = ui.make_persistent_id(("media_table_row", &f.path));
                let resp = ui.interact(rect, wid, Sense::click());
                ui.painter().rect_filled(rect, 6, if sel { ACCENT_BG } else if resp.hovered() { Color32::from_rgb(243, 245, 250) } else { Color32::WHITE });
                ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(0.5, Color32::from_rgb(238, 238, 234)));

                if is_video {
                    self.icons.paint(ui, "icon_video", egui::Rect::from_center_size(rect.left_center() + Vec2::new(20.0, 0.0), Vec2::new(24.0, 24.0)));
                } else {
                    self.icons.paint(ui, "nav_music", egui::Rect::from_center_size(rect.left_center() + Vec2::new(20.0, 0.0), Vec2::new(22.0, 22.0)));
                }
                let max_name = ((avail_w - 360.0) / 8.0).max(12.0) as usize;
                let name = if f.name.chars().count() > max_name {
                    format!("{}…", f.name.chars().take(max_name.saturating_sub(1)).collect::<String>())
                } else {
                    f.name.clone()
                };
                ui.painter().text(Pos2::new(rect.left() + 38.0, rect.top() + 11.0), egui::Align2::LEFT_TOP, name, egui::FontId::proportional(12.5), TEXT_MAIN);
                ui.painter().text(Pos2::new(rect.right() - 300.0, rect.top() + 11.0), egui::Align2::LEFT_TOP, if is_video || f.duration_ms.is_some() { f.duration_string() } else { "-".into() }, egui::FontId::proportional(11.5), TEXT_SUB);
                ui.painter().text(Pos2::new(rect.right() - 200.0, rect.top() + 11.0), egui::Align2::LEFT_TOP, fmt_bytes(f.size), egui::FontId::proportional(11.5), TEXT_SUB);
                ui.painter().text(Pos2::new(rect.right() - 130.0, rect.top() + 11.0), egui::Align2::LEFT_TOP, f.date_string(), egui::FontId::proportional(11.5), TEXT_SUB);

                if resp.double_clicked() {
                    open_file = Some((f.path.clone(), f.name.clone()));
                } else if resp.clicked() {
                    let (ctrl, shift) = ui.input(|i| (i.modifiers.ctrl, i.modifiers.shift));
                    self.handle_click_select(&ordered_paths, &f.path, ctrl, shift);
                }
                if resp.clicked_by(egui::PointerButton::Secondary) && !self.selected_files.contains(&f.path) {
                    self.handle_click_select(&ordered_paths, &f.path, false, false);
                }
                let f_clone = f.clone();
                resp.context_menu(|ui| {
                    let sel_now = self.selected_files.contains(&f_clone.path);
                    if ui.button("在电脑播放").clicked() {
                        open_file = Some((f_clone.path.clone(), f_clone.name.clone()));
                        ui.close_menu();
                    }
                    if ui.button("导出到 Windows").clicked() {
                        export_files = if sel_now {
                            pool.iter().filter(|x| self.selected_files.contains(&x.path)).cloned().collect()
                        } else { vec![f_clone.clone()] };
                        ui.close_menu();
                    }
                    if ui.button("复制路径").clicked() {
                        ui.ctx().copy_text(f_clone.path.clone());
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("删除 (Del)").clicked() {
                        delete_files = if sel_now {
                            pool.iter().filter(|x| self.selected_files.contains(&x.path)).cloned().collect()
                        } else { vec![f_clone.clone()] };
                        ui.close_menu();
                    }
                });
            }
            ui.advance_cursor_after_rect(Rect::from_min_size(origin, Vec2::new(avail_w, total_h)));
            Rect::from_min_max(Pos2::new(origin.x, origin.y + view_top), Pos2::new(origin.x + avail_w, origin.y + view_bottom))
        }).inner;

        self.update_marquee(ui.ctx(), view_rect, &all_rects, MarqueeStart::Anywhere, &[]);

        if let Some((p, n)) = open_file {
            self.open_file_on_pc(&p, &n);
        }
        if !export_files.is_empty() {
            self.export_files(export_files);
        }
        if !delete_files.is_empty() {
            self.request_delete_files(delete_files);
        }
    }
}
