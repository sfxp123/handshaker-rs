use crate::app::HandShakerApp;
use crate::model::{parent_remote, RemoteFile};
use crate::thumbs::is_thumb_decodable;
use crate::views::{draw_placeholder_icon, segmented_tabs, small_action_button, BG_CARD, BORDER, TEXT_MAIN, TEXT_SUB};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::collections::BTreeMap;

impl HandShakerApp {
    pub fn render_photos(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if segmented_tabs(ui, &["最近", "全部", "相机", "相册"], &mut self.photo_tab, 34.0) {
                self.thumbs.cancel_pending();
                self.selected_files.clear();
                self.photo_album_filter = None;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if small_action_button(ui, "刷新", true).clicked() {
                    self.thumbs.clear_memory();
                    self.spawn_load_media(crate::adb::MediaKind::Image);
                }
                ui.add_sized([90.0, 20.0], egui::Slider::new(&mut self.photo_grid, 112.0..=208.0).show_value(false));
                ui.label(RichText::new("缩略图").size(12.0).color(TEXT_SUB));
            });
        });
        ui.add_space(8.0);

        if self.photo_tab == 3 && self.photo_album_filter.is_none() {
            self.render_album_grid(ui);
            return;
        }

        let now = chrono::Local::now().timestamp();
        let mut pool: Vec<RemoteFile> = self.photos.iter().filter(|f| {
            let in_tab = match self.photo_tab {
                0 => f.mtime_secs >= now - 45 * 86400,
                1 => true,
                2 => f.path.to_lowercase().contains("/dcim/"),
                _ => self.photo_album_filter.as_deref().map(|dir| parent_remote(&f.path) == dir).unwrap_or(true),
            };
            if !in_tab {
                return false;
            }
            if self.search_text.trim().is_empty() {
                return true;
            }
            let q = self.search_text.to_lowercase();
            f.name.to_lowercase().contains(&q) || f.path.to_lowercase().contains(&q)
        }).cloned().collect();
        let _ = pool.len();

        ui.horizontal(|ui| {
            if self.photo_album_filter.is_some() {
                if small_action_button(ui, "← 返回相册", true).clicked() {
                    self.thumbs.cancel_pending();
                    self.photo_album_filter = None;
                    self.selected_files.clear();
                }
                ui.label(RichText::new(self.photo_album_filter.as_deref().unwrap_or("")).size(12.0).color(TEXT_SUB));
            }
            let sel_pool = self.selected_from(&pool);
            if small_action_button(ui, "导入图片到手机", true).clicked() {
                if let Some(files) = rfd::FileDialog::new().add_filter("图片", &["jpg", "jpeg", "png", "webp", "bmp"]).pick_files() {
                    self.import_local_files(files, "/sdcard/Pictures/HandShaker".into());
                }
            }
            if small_action_button(ui, "导出到 Windows", !sel_pool.is_empty()).clicked() {
                self.export_files(sel_pool.clone());
            }
            if small_action_button(ui, "删除", !sel_pool.is_empty()).clicked() {
                self.request_delete_files(sel_pool.clone());
            }
            if small_action_button(ui, "全选", true).clicked() {
                for f in &pool {
                    self.selected_files.insert(f.path.clone());
                }
            }
            if small_action_button(ui, "取消选择", !self.selected_files.is_empty()).clicked() {
                self.selected_files.clear();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.search_text).desired_width(180.0).hint_text("搜索文件名或路径..."));
            });
        });
        ui.add_space(6.0);

        let rect = ui.available_rect_before_wrap();
        ui.painter().text(
            Pos2::new(rect.right(), rect.top() + 4.0),
            egui::Align2::RIGHT_TOP,
            format!("共 {} 项", pool.len()),
            egui::FontId::proportional(11.5),
            TEXT_SUB,
        );
        ui.add_space(4.0);

        if self.loading_photos {
            ui.label(RichText::new("正在加载图片列表...").size(13.0).color(TEXT_SUB));
            return;
        }
        if let Some(err) = &self.photos_error {
            ui.label(RichText::new(format!("读取媒体库失败: {}", err)).size(12.0).color(Color32::from_rgb(200, 80, 70)));
        }
        if pool.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.label(RichText::new("这里还没有图片").size(15.0).color(TEXT_SUB));
                ui.label(RichText::new("可点击上方“导入图片到手机”或直接把图片文件拖入窗口").size(12.0).color(TEXT_SUB));
            });
            return;
        }

        let card_w = self.photo_grid;
        let card_h = card_w + 44.0;
        let avail_w = ui.available_width().max(100.0);
        let cols = ((avail_w / (card_w + 12.0)).floor() as usize).max(1);
        let num_rows = (pool.len() + cols - 1) / cols;
        let visible_paths: Vec<String> = pool.iter().map(|f| f.path.clone()).collect();
        let serial = self.selected_serial.clone().unwrap_or_default();
        let mut preview_at: Option<usize> = None;
        let mut export_files: Vec<RemoteFile> = Vec::new();
        let mut delete_one: Option<RemoteFile> = None;

        let card_fill = Color32::WHITE;
        egui::Frame::default().fill(BG_CARD).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, card_h + 10.0, num_rows, |ui, row_range| {
                for row in row_range {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        for col in 0..cols {
                            let idx = row * cols + col;
                            if idx >= pool.len() {
                                break;
                            }
                            let f = &pool[idx];
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                            let selected = self.selected_files.contains(&f.path);
                            ui.painter().rect_filled(rect, 6, if selected { Color32::from_rgb(232, 241, 253) } else { card_fill });
                            ui.painter().rect_stroke(
                                rect,
                                6,
                                Stroke::new(1.0, if selected { Color32::from_rgb(90, 150, 222) } else { BORDER }),
                                egui::StrokeKind::Inside,
                            );
                            let img_side = card_w - 12.0;
                            let img_rect = Rect::from_center_size(rect.center_top() + Vec2::new(0.0, img_side / 2.0 + 6.0), Vec2::new(img_side, img_side));
                            if is_thumb_decodable(f) {
                                if let Some(tex) = self.thumbs.get(ui.ctx(), &self.rt, &serial, f) {
                                    let sz = tex.size_vec2();
                                    let scale = (img_side / sz.x).max(img_side / sz.y);
                                    let uv_w = (img_side / (sz.x * scale)).min(1.0);
                                    let uv_h = (img_side / (sz.y * scale)).min(1.0);
                                    let uv = Rect::from_min_size(Pos2::new((1.0 - uv_w) * 0.5, (1.0 - uv_h) * 0.5), Vec2::new(uv_w, uv_h));
                                    ui.painter().image(tex.id(), img_rect, uv, Color32::WHITE);
                                } else {
                                    ui.painter().rect_filled(img_rect, 4, Color32::from_rgb(240, 240, 236));
                                    ui.painter().text(img_rect.center(), egui::Align2::CENTER_CENTER, "加载中", egui::FontId::proportional(11.0), TEXT_SUB);
                                }
                            } else {
                                ui.painter().rect_filled(img_rect, 4, Color32::from_rgb(244, 238, 222));
                                ui.painter().text(img_rect.center(), egui::Align2::CENTER_CENTER, "HEIC / 原图预览", egui::FontId::proportional(10.5), TEXT_SUB);
                            }

                            // Checkbox at top-right of thumbnail
                            let cb_rect = Rect::from_min_size(img_rect.right_top() + Vec2::new(-22.0, 4.0), Vec2::new(18.0, 18.0));
                            ui.painter().rect_filled(cb_rect, 9, if selected { Color32::from_rgb(74, 140, 220) } else { Color32::from_rgba_unmultiplied(255, 255, 255, 220) });
                            if selected {
                                ui.painter().text(cb_rect.center(), egui::Align2::CENTER_CENTER, "✓", egui::FontId::proportional(12.0), Color32::WHITE);
                            }

                            let max_chars = ((card_w / 11.0) as usize).max(6);
                            let label: String = if f.name.chars().count() > max_chars {
                                let take = max_chars.saturating_sub(3);
                                format!("{}...", f.name.chars().take(take).collect::<String>())
                            } else {
                                f.name.clone()
                            };
                            ui.painter().text(Pos2::new(rect.left() + 6.0, rect.bottom() - 34.0), egui::Align2::LEFT_TOP, label, egui::FontId::proportional(11.5), TEXT_MAIN);
                            ui.painter().text(Pos2::new(rect.left() + 6.0, rect.bottom() - 17.0), egui::Align2::LEFT_TOP, f.date_string(), egui::FontId::proportional(10.0), TEXT_SUB);

                            if resp.double_clicked() {
                                preview_at = Some(idx);
                            } else if resp.clicked() {
                                let additive = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
                                let over_cb = cb_rect.contains(ui.ctx().pointer_interact_pos().unwrap_or(Pos2::ZERO));
                                self.toggle_select(&f.path, additive || over_cb);
                            }

                            let ctx_menu_path = f.path.clone();
                            resp.context_menu(|ui| {
                                if ui.button("预览大图").clicked() {
                                    preview_at = Some(idx);
                                    ui.close_menu();
                                }
                                if ui.button("导出到 Windows").clicked() {
                                    if selected {
                                        export_files = pool.iter().filter(|x| self.selected_files.contains(&x.path)).cloned().collect();
                                    } else {
                                        export_files = vec![f.clone()];
                                    }
                                    ui.close_menu();
                                }
                                if ui.button("复制文件路径").clicked() {
                                    ui.ctx().copy_text(ctx_menu_path.clone());
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button("删除").clicked() {
                                    delete_one = Some(f.clone());
                                    ui.close_menu();
                                }
                            });
                        }
                    });
                    ui.add_space(10.0);
                }
            });
        });

        if let Some(idx) = preview_at {
            self.open_preview(visible_paths, idx);
        }
        if !export_files.is_empty() {
            self.export_files(export_files);
        }
        if let Some(f) = delete_one {
            self.request_delete_files(vec![f]);
        }
    }

    fn render_album_grid(&mut self, ui: &mut egui::Ui) {
        let mut groups: BTreeMap<String, Vec<RemoteFile>> = BTreeMap::new();
        for f in &self.photos {
            let dir = parent_remote(&f.path);
            groups.entry(dir).or_default().push(f.clone());
        }
        let mut albums: Vec<(String, String, usize, RemoteFile)> = Vec::new();
        for (dir, files) in groups {
            let name = dir.rsplit('/').next().unwrap_or(&dir).to_string();
            let cover = files.first().cloned().unwrap();
            let count = files.len();
            albums.push((dir, name, count, cover));
        }
        albums.sort_by(|a, b| b.2.cmp(&a.2));
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("所有相册（{} 个）", albums.len())).size(13.0).color(TEXT_SUB));
        });
        ui.add_space(8.0);
        if albums.is_empty() {
            ui.label(RichText::new("暂无相册").color(TEXT_SUB));
            return;
        }
        let serial = self.selected_serial.clone().unwrap_or_default();
        let mut chosen: Option<String> = None;
        let card_w = 200.0;
        let card_h = 232.0;
        let cols = ((ui.available_width() / (card_w + 16.0)).floor() as usize).max(1);
        let rows = (albums.len() + cols - 1) / cols;
        egui::ScrollArea::vertical().show_rows(ui, card_h + 12.0, rows, |ui, range| {
            for r in range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    for c in 0..cols {
                        let i = r * cols + c;
                        if i >= albums.len() {
                            break;
                        }
                        let (dir, name, count, cover) = &albums[i];
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                        ui.painter().rect_filled(rect, 8, Color32::WHITE);
                        ui.painter().rect_stroke(rect, 8, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
                        let img_rect = Rect::from_min_size(rect.min + Vec2::new(10.0, 10.0), Vec2::new(card_w - 20.0, 160.0));
                        if let Some(tex) = self.thumbs.get(ui.ctx(), &self.rt, &serial, cover) {
                            let sz = tex.size_vec2();
                            let scale = (img_rect.width() / sz.x).max(img_rect.height() / sz.y);
                            let uw = (img_rect.width() / (sz.x * scale)).min(1.0);
                            let uh = (img_rect.height() / (sz.y * scale)).min(1.0);
                            ui.painter().image(tex.id(), img_rect, Rect::from_min_size(Pos2::new((1.0 - uw) / 2.0, (1.0 - uh) / 2.0), Vec2::new(uw, uh)), Color32::WHITE);
                        } else {
                            draw_placeholder_icon(ui, img_rect, "folder");
                        }
                        ui.painter().text(Pos2::new(rect.left() + 12.0, rect.bottom() - 54.0), egui::Align2::LEFT_TOP, format!("{}", name), egui::FontId::proportional(13.0), TEXT_MAIN);
                        ui.painter().text(Pos2::new(rect.left() + 12.0, rect.bottom() - 30.0), egui::Align2::LEFT_TOP, format!("{} 张", count), egui::FontId::proportional(11.5), TEXT_SUB);
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            chosen = Some(dir.clone());
                        }
                    }
                });
                ui.add_space(12.0);
            }
        });
        if let Some(dir) = chosen {
            self.thumbs.cancel_pending();
            self.photo_album_filter = Some(dir);
            self.selected_files.clear();
        }
    }
}
