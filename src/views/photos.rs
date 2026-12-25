use crate::app::HandShakerApp;
use crate::interaction::MarqueeStart;
use crate::model::{parent_remote, RemoteFile};
use crate::selection;
use crate::thumbs::is_thumb_decodable;
use crate::timeline::{group_by_day, group_by_month, group_by_year, in_scope_ts, DayGroup};
use crate::views::{
    draw_placeholder_icon, segmented_tabs, small_action_button, ACCENT, ACCENT_BG, ACCENT_TEXT,
    BG_CARD, BORDER, TEXT_MAIN, TEXT_SUB,
};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Vec2};
use std::collections::{BTreeMap, BTreeSet, HashSet};

const CHECK_RADIUS: f32 = 10.0;

fn toggle_local_sel(set: &mut HashSet<String>, path: &str) {
    if !set.insert(path.to_string()) {
        set.remove(path);
    }
}

fn matches_query(f: &RemoteFile, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    f.name.to_lowercase().contains(q) || f.path.to_lowercase().contains(q)
}

fn paint_tex_cover(ui: &egui::Ui, tex: &TextureHandle, rect: Rect) {
    let sz = tex.size_vec2();
    if sz.x <= 0.0 || sz.y <= 0.0 {
        return;
    }
    let scale = (rect.width() / sz.x).max(rect.height() / sz.y);
    let uv_w = (rect.width() / (sz.x * scale)).min(1.0);
    let uv_h = (rect.height() / (sz.y * scale)).min(1.0);
    let uv = Rect::from_min_size(Pos2::new((1.0 - uv_w) * 0.5, (1.0 - uv_h) * 0.5), Vec2::new(uv_w, uv_h));
    ui.painter().image(tex.id(), rect, uv, Color32::WHITE);
}

fn paint_search_pill(ui: &mut egui::Ui, text: &mut String) {
    egui::Frame::default()
        .fill(Color32::from_rgb(237, 239, 244))
        .stroke(Stroke::new(1.0, Color32::from_rgb(228, 231, 238)))
        .corner_radius(16.0)
        .inner_margin(egui::Margin::symmetric(12, 3))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(text)
                    .frame(false)
                    .desired_width(176.0)
                    .hint_text("搜索照片名或路径..."),
            );
        });
}

fn paint_check_badge(ui: &egui::Ui, center: Pos2, selected: bool) {
    let p = ui.painter();
    if selected {
        p.circle_filled(center, CHECK_RADIUS, ACCENT);
        p.circle_stroke(center, CHECK_RADIUS, Stroke::new(1.5, Color32::WHITE));
        p.text(center, egui::Align2::CENTER_CENTER, "✓", egui::FontId::proportional(12.0), Color32::WHITE);
    } else {
        p.circle_filled(center, CHECK_RADIUS, Color32::from_rgba_unmultiplied(255, 255, 255, 215));
        p.circle_stroke(center, CHECK_RADIUS, Stroke::new(1.2, Color32::from_rgba_unmultiplied(96, 102, 116, 165)));
    }
}

struct DayBlock {
    group: DayGroup,
    top_y: f32,
    grid_y: f32,
    num_rows: usize,
    end_y: f32,
}

impl HandShakerApp {
    fn paint_photo_content(&mut self, ui: &mut egui::Ui, f: &RemoteFile, img_rect: Rect, radius: u8, serial: &str) {
        ui.painter().rect_filled(img_rect, radius, Color32::from_rgb(235, 237, 242));
        if is_thumb_decodable(f) {
            if let Some(tex) = self.thumbs.get(ui.ctx(), &self.rt, serial, f) {
                ui.painter().image(tex.id(), img_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            } else {
                ui.painter().text(img_rect.center(), egui::Align2::CENTER_CENTER, "加载中", egui::FontId::proportional(11.0), TEXT_SUB);
            }
        } else {
            ui.painter().text(img_rect.center(), egui::Align2::CENTER_CENTER, "HEIC 原图预览", egui::FontId::proportional(11.0), TEXT_SUB);
        }
    }

    fn paint_mosaic_slot(&mut self, ui: &mut egui::Ui, file: Option<&RemoteFile>, slot: Rect, serial: &str) {
        ui.painter().rect_filled(slot, 6, Color32::from_rgb(232, 235, 241));
        if let Some(f) = file {
            if is_thumb_decodable(f) {
                if let Some(tex) = self.thumbs.get(ui.ctx(), &self.rt, serial, f) {
                    paint_tex_cover(ui, &tex, slot);
                }
            } else {
                draw_placeholder_icon(ui, slot, "photo");
            }
        }
    }

    fn paint_mosaic3(&mut self, ui: &mut egui::Ui, files: &[RemoteFile], area: Rect, serial: &str) {
        let n = files.len().min(3);
        match n {
            0 => {
                ui.painter().rect_filled(area, 8, Color32::from_rgb(233, 236, 242));
            }
            1 => {
                self.paint_mosaic_slot(ui, files.get(0), area, serial);
            }
            2 => {
                let w = (area.width() - 6.0) / 2.0;
                let r1 = Rect::from_min_size(area.min, Vec2::new(w, area.height()));
                let r2 = Rect::from_min_size(Pos2::new(area.left() + w + 6.0, area.top()), Vec2::new(w, area.height()));
                self.paint_mosaic_slot(ui, files.get(0), r1, serial);
                self.paint_mosaic_slot(ui, files.get(1), r2, serial);
            }
            _ => {
                let lw = area.width() * 0.64;
                let rw = area.width() - lw - 6.0;
                let h1 = (area.height() - 6.0) / 2.0;
                let r1 = Rect::from_min_size(area.min, Vec2::new(lw, area.height()));
                let r2 = Rect::from_min_size(Pos2::new(area.left() + lw + 6.0, area.top()), Vec2::new(rw, h1));
                let r3 = Rect::from_min_size(Pos2::new(area.left() + lw + 6.0, area.top() + h1 + 6.0), Vec2::new(rw, h1));
                self.paint_mosaic_slot(ui, files.get(0), r1, serial);
                self.paint_mosaic_slot(ui, files.get(1), r2, serial);
                self.paint_mosaic_slot(ui, files.get(2), r3, serial);
            }
        }
    }

    pub fn render_photos(&mut self, ui: &mut egui::Ui) {
        let mut photo_tab = self.photo_tab;
        let mut search_text = self.search_text.clone();
        let mut photo_grid = self.photo_grid;
        let mut photo_album_filter = self.photo_album_filter.clone();

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if segmented_tabs(ui, &["时间轴", "全部", "相机", "相册"], &mut photo_tab, 34.0) {
                self.thumbs.cancel_pending();
                self.selected_files.clear();
                self.select_anchor = None;
                self.select_all_requested = false;
                photo_album_filter = None;
                self.timeline_scope = None;
                self.timeline_jump_to = None;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if small_action_button(ui, "刷新", true).clicked() {
                    self.thumbs.clear_memory();
                    self.spawn_load_media(crate::adb::MediaKind::Image);
                }
                paint_search_pill(ui, &mut search_text);
                ui.label(RichText::new("缩略图").size(11.5).color(TEXT_SUB));
                ui.add(egui::Slider::new(&mut photo_grid, 110.0..=220.0).show_value(false).trailing_fill(false));
            });
        });
        ui.add_space(10.0);

        if photo_tab == 0 && photo_album_filter.is_none() {
            self.photo_tab = photo_tab;
            self.search_text = search_text;
            self.photo_grid = photo_grid;
            self.render_timeline(ui);
            return;
        }

        if photo_tab == 3 && photo_album_filter.is_none() {
            self.photo_tab = photo_tab;
            self.search_text = search_text;
            self.photo_grid = photo_grid;
            self.render_album_grid(ui);
            return;
        }

        let pool: Vec<RemoteFile> = self.photos.iter().filter(|f| {
            let in_tab = match photo_tab {
                1 => true,
                2 => f.path.to_lowercase().contains("/dcim/"),
                _ => photo_album_filter.as_deref().map(|dir| parent_remote(&f.path) == dir).unwrap_or(true),
            };
            in_tab && matches_query(f, search_text.trim())
        }).cloned().collect();
        if self.select_all_requested {
            self.select_all_requested = false;
            self.selected_files = pool.iter().map(|f| f.path.clone()).collect();
            self.select_anchor = pool.last().map(|f| f.path.clone());
        }
        let all_paths: Vec<String> = pool.iter().map(|f| f.path.clone()).collect();

        let mut selected = self.selected_files.clone();
        let mut anchor = self.select_anchor.clone();
        let mut preview_req: Option<usize> = None;
        let mut export_now: Vec<RemoteFile> = Vec::new();
        let mut delete_now: Option<RemoteFile> = None;
        let mut multi_delete_now: Vec<RemoteFile> = Vec::new();
        let mut do_import = false;
        let mut do_export = false;
        let mut do_delete = false;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if photo_album_filter.is_some() {
                if small_action_button(ui, "← 返回相册", true).clicked() {
                    self.thumbs.cancel_pending();
                    photo_album_filter = None;
                    selected.clear();
                }
                ui.label(RichText::new(photo_album_filter.as_deref().unwrap_or("")).size(12.0).color(TEXT_SUB));
                ui.add_space(6.0);
            }
            if small_action_button(ui, "导入图片到手机", true).clicked() {
                do_import = true;
            }
            if small_action_button(ui, "导出到 Windows", !selected.is_empty()).clicked() {
                do_export = true;
            }
            if small_action_button(ui, "删除", !selected.is_empty()).clicked() {
                do_delete = true;
            }
            if small_action_button(ui, "全选", true).clicked() {
                for f in &pool {
                    selected.insert(f.path.clone());
                }
            }
            if !selected.is_empty() {
                if small_action_button(ui, "取消选择", true).clicked() {
                    selected.clear();
                }
                ui.label(RichText::new(format!("已选 {} 项", selected.len())).size(12.0).color(ACCENT_TEXT).strong());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("共 {} 张 · 单击看大图，点圆圈多选", pool.len())).size(11.5).color(TEXT_SUB));
            });
        });
        ui.add_space(8.0);

        if do_import {
            if let Some(files) = rfd::FileDialog::new().add_filter("图片", &["jpg", "jpeg", "png", "webp", "bmp"]).pick_files() {
                self.import_local_files(files, "/sdcard/Pictures/HandShaker".into());
            }
        }
        if do_export {
            let sel: Vec<RemoteFile> = pool.iter().filter(|f| selected.contains(&f.path)).cloned().collect();
            self.export_files(sel);
        }
        if do_delete {
            let sel: Vec<RemoteFile> = pool.iter().filter(|f| selected.contains(&f.path)).cloned().collect();
            self.request_delete_files(sel);
        }

        if self.loading_photos && pool.is_empty() {
            ui.add_space(50.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("正在加载手机照片...").size(14.0).color(TEXT_SUB));
            });
            self.photo_tab = photo_tab;
            self.search_text = search_text;
            self.photo_grid = photo_grid;
            self.photo_album_filter = photo_album_filter;
            self.selected_files = selected;
            self.select_anchor = anchor;
            return;
        }
        if let Some(err) = &self.photos_error {
            ui.label(RichText::new(format!("读取媒体库失败: {}", err)).size(12.0).color(Color32::from_rgb(200, 80, 70)));
        }
        if pool.is_empty() {
            ui.add_space(50.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("这里还没有照片").size(15.0).color(TEXT_MAIN));
                ui.add_space(6.0);
                ui.label(RichText::new("点击「导入图片到手机」添加照片，或直接把图片拖入窗口").size(12.0).color(TEXT_SUB));
            });
            self.photo_tab = photo_tab;
            self.search_text = search_text;
            self.photo_grid = photo_grid;
            self.photo_album_filter = photo_album_filter;
            self.selected_files = selected;
            self.select_anchor = anchor;
            return;
        }

        let card_w = photo_grid;
        let card_h = card_w + 40.0;
        let stride_y = card_h + 10.0;
        let avail_w = ui.available_width().max(120.0);
        let cols = ((avail_w / (card_w + 10.0)).floor() as usize).max(1);
        let num_rows = (pool.len() + cols - 1) / cols;
        let serial = self.selected_serial.clone().unwrap_or_default();
        let mut all_rects: Vec<(String, Rect)> = Vec::with_capacity(pool.len());
        let mut cb_rects: Vec<Rect> = Vec::with_capacity(pool.len());

        let grid_outer = ui.available_rect_before_wrap();
        let grid_total_h = num_rows as f32 * stride_y;
        let grid_edge = self.marquee_edge_scroll(ui.ctx(), grid_outer);
        let mut grid_sa = egui::ScrollArea::vertical().auto_shrink([false, false]).drag_to_scroll(false);
        if grid_edge != 0.0 {
            grid_sa = grid_sa.vertical_scroll_offset((self.marquee_cur_scroll + grid_edge).clamp(0.0, (grid_total_h - grid_outer.height()).max(0.0)));
        }

        let frame_out = egui::Frame::default().fill(BG_CARD).corner_radius(12).stroke(Stroke::new(1.0, BORDER)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            grid_sa.show_viewport(ui, |ui, viewport| {
                let origin = ui.cursor().min;
                let total_h = num_rows as f32 * stride_y;
                for idx in 0..pool.len() {
                    let r = idx / cols;
                    let c = idx % cols;
                    let rect = Rect::from_min_size(
                        Pos2::new(origin.x + c as f32 * (card_w + 10.0), origin.y + r as f32 * stride_y),
                        Vec2::new(card_w, card_h),
                    );
                    all_rects.push((pool[idx].path.clone(), rect));
                    let side = card_w - 10.0;
                    let img_right = rect.left() + 5.0 + side;
                    let cb_center = Pos2::new(img_right - 15.0, rect.top() + 5.0 + 15.0);
                    cb_rects.push(Rect::from_center_size(cb_center, Vec2::new(CHECK_RADIUS * 2.6, CHECK_RADIUS * 2.6)));
                }

                let view_top = viewport.min.y;
                let view_bottom = viewport.max.y;
                let r_start = ((view_top / stride_y).floor() as usize).min(num_rows);
                let r_end = ((view_bottom / stride_y).ceil() as usize).saturating_add(1).min(num_rows);

                for row in r_start..r_end {
                    for col in 0..cols {
                        let idx = row * cols + col;
                        if idx >= pool.len() {
                            break;
                        }
                        let f = &pool[idx];
                        let rect = all_rects[idx].1;
                        let is_sel = selected.contains(&f.path);
                        let wid = ui.make_persistent_id(("photo_grid_card", &f.path));
                        let resp = ui.interact(rect, wid, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(rect, 10, if is_sel { ACCENT_BG } else { Color32::WHITE });
                        ui.painter().rect_stroke(rect, 10, Stroke::new(1.0, if is_sel { ACCENT } else { BORDER }), egui::StrokeKind::Inside);

                        let side = card_w - 10.0;
                        let img_rect = Rect::from_center_size(rect.center_top() + Vec2::new(0.0, side / 2.0 + 5.0), Vec2::new(side, side));
                        self.paint_photo_content(ui, f, img_rect, 10, &serial);

                        let cb_center = Pos2::new(img_rect.right() - 15.0, img_rect.top() + 15.0);
                        let cb_rect = Rect::from_center_size(cb_center, Vec2::new(CHECK_RADIUS * 2.6, CHECK_RADIUS * 2.6));
                        if is_sel || resp.hovered() || !selected.is_empty() {
                            paint_check_badge(ui, cb_center, is_sel);
                        }

                        let max_chars = ((card_w / 11.0) as usize).max(5);
                        let label: String = if f.name.chars().count() > max_chars {
                            format!("{}...", f.name.chars().take(max_chars.saturating_sub(3)).collect::<String>())
                        } else {
                            f.name.clone()
                        };
                        ui.painter().text(Pos2::new(rect.left() + 7.0, rect.bottom() - 30.0), egui::Align2::LEFT_TOP, label, egui::FontId::proportional(11.0), TEXT_MAIN);
                        ui.painter().text(Pos2::new(rect.left() + 7.0, rect.bottom() - 15.0), egui::Align2::LEFT_TOP, f.date_string(), egui::FontId::proportional(10.0), TEXT_SUB);

                        let over_cb = ui.ctx().pointer_interact_pos().map(|p| cb_rect.contains(p)).unwrap_or(false);
                        if resp.clicked() {
                            let (ctrl, shift) = ui.input(|i| (i.modifiers.ctrl, i.modifiers.shift));
                            if over_cb {
                                toggle_local_sel(&mut selected, &f.path);
                                anchor = Some(f.path.clone());
                            } else if ctrl || shift {
                                selection::apply_click(&mut selected, &mut anchor, &all_paths, &f.path, ctrl, shift);
                            } else {
                                preview_req = Some(idx);
                            }
                        }
                        if resp.clicked_by(egui::PointerButton::Secondary) && !selected.contains(&f.path) {
                            selected.clear();
                            selected.insert(f.path.clone());
                            anchor = Some(f.path.clone());
                        }

                        let f_clone = f.clone();
                        resp.context_menu(|ui| {
                            let sel_now = selected.contains(&f_clone.path);
                            if ui.button("预览大图").clicked() {
                                preview_req = Some(idx);
                                ui.close_menu();
                            }
                            if ui.button("导出到 Windows").clicked() {
                                export_now = if sel_now { pool.iter().filter(|x| selected.contains(&x.path)).cloned().collect() } else { vec![f_clone.clone()] };
                                ui.close_menu();
                            }
                            if ui.button("复制文件路径").clicked() {
                                ui.ctx().copy_text(f_clone.path.clone());
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button("删除 (Del)").clicked() {
                                if sel_now {
                                    multi_delete_now = pool.iter().filter(|x| selected.contains(&x.path)).cloned().collect();
                                } else {
                                    delete_now = Some(f_clone.clone());
                                }
                                ui.close_menu();
                            }
                        });
                    }
                }
                ui.advance_cursor_after_rect(Rect::from_min_size(origin, Vec2::new(avail_w, total_h)));
                Rect::from_min_max(Pos2::new(origin.x, origin.y + view_top), Pos2::new(origin.x + avail_w, origin.y + view_bottom))
            })
        }).inner;

        self.marquee_cur_scroll = frame_out.state.offset.y;
        let view_rect_opt = frame_out.inner;
        let _ = self.update_marquee(ui.ctx(), view_rect_opt, &all_rects, MarqueeStart::Anywhere, &cb_rects);

        self.photo_tab = photo_tab;
        self.search_text = search_text;
        self.photo_grid = photo_grid;
        self.photo_album_filter = photo_album_filter;
        self.selected_files = selected;
        self.select_anchor = anchor;

        if let Some(idx) = preview_req {
            self.open_preview(all_paths, idx);
        }
        if !export_now.is_empty() {
            self.export_files(export_now);
        }
        if !multi_delete_now.is_empty() {
            self.request_delete_files(multi_delete_now);
        } else if let Some(f) = delete_now {
            self.request_delete_files(vec![f]);
        }
    }

    fn render_timeline(&mut self, ui: &mut egui::Ui) {
        let mut scale = self.timeline_scale;
        let mut scope = self.timeline_scope;
        let mut jump_to: Option<f32> = None;
        let search_text = self.search_text.clone();

        let q = search_text.trim().to_lowercase();
        let all_matched: Vec<RemoteFile> = self.photos.iter().filter(|f| matches_query(f, &q)).cloned().collect();

        let mut do_import = false;
        let mut do_export = false;
        let mut do_delete = false;
        let mut do_select_all_view = false;
        let mut do_clear_sel = false;
        let mut clear_scope = false;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if segmented_tabs(ui, &["日", "月", "年"], &mut scale, 32.0) {
                self.thumbs.cancel_pending();
                scale = scale.min(2);
                if scale == 2 {
                    scope = None;
                }
                jump_to = Some(0.0);
            }
            if let Some((sy, sm)) = scope {
                if scale != 2 {
                    let label = if sm == 0 { format!("正在浏览：{}年", sy) } else { format!("正在浏览：{}年{}月", sy, sm) };
                    egui::Frame::default().fill(ACCENT_BG).stroke(Stroke::new(1.0, Color32::from_rgb(245, 214, 150))).corner_radius(14.0).inner_margin(egui::Margin::symmetric(10, 3)).show(ui, |ui| {
                        ui.label(RichText::new(label).size(12.0).color(ACCENT_TEXT).strong());
                    });
                    if small_action_button(ui, "返回全部时间", true).clicked() {
                        clear_scope = true;
                    }
                }
            } else if scale == 0 {
                ui.label(RichText::new("按拍摄时间排列 · 拖动右侧时间轴快速跳转").size(11.5).color(TEXT_SUB));
            } else if scale == 1 {
                ui.label(RichText::new("点击月份卡片进入该月时间轴").size(11.5).color(TEXT_SUB));
            } else {
                ui.label(RichText::new("点击年份卡片进入该年时间轴").size(11.5).color(TEXT_SUB));
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut sel = self.selected_files.clone();
                if !sel.is_empty() {
                    if small_action_button(ui, &format!("取消 ({})", sel.len()), true).clicked() {
                        do_clear_sel = true;
                    }
                    if small_action_button(ui, "删除", true).clicked() {
                        do_delete = true;
                    }
                    if small_action_button(ui, "导出", true).clicked() {
                        do_export = true;
                    }
                    ui.label(RichText::new(format!("已选 {}", sel.len())).size(12.0).color(ACCENT_TEXT).strong());
                } else {
                    sel.clear();
                }
                if small_action_button(ui, "导入图片", true).clicked() {
                    do_import = true;
                }
            });
        });
        ui.add_space(10.0);

        self.timeline_scale = scale;
        self.timeline_scope = scope;
        self.search_text = search_text.clone();

        if clear_scope {
            self.timeline_scope = None;
            jump_to = Some(0.0);
        }
        if do_clear_sel {
            self.selected_files.clear();
        }
        if do_export {
            let sel: Vec<RemoteFile> = self.photos.iter().filter(|f| self.selected_files.contains(&f.path)).cloned().collect();
            self.export_files(sel);
        }
        if do_delete {
            let sel: Vec<RemoteFile> = self.photos.iter().filter(|f| self.selected_files.contains(&f.path)).cloned().collect();
            self.request_delete_files(sel);
        }
        if do_import {
            if let Some(files) = rfd::FileDialog::new().add_filter("图片", &["jpg", "jpeg", "png", "webp", "bmp"]).pick_files() {
                self.import_local_files(files, "/sdcard/Pictures/HandShaker".into());
            }
        }

        if self.loading_photos && self.photos.is_empty() {
            ui.add_space(50.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("正在从手机加载照片时间轴...").size(14.0).color(TEXT_SUB));
            });
            return;
        }

        let serial = self.selected_serial.clone().unwrap_or_default();
        let now_ts = chrono::Local::now().timestamp();

        if scale == 1 {
            self.render_timeline_months(ui, &all_matched, self.timeline_scope, &serial);
            return;
        }
        if scale == 2 {
            self.render_timeline_years(ui, &all_matched, &serial);
            return;
        }

        let scoped_files: Vec<RemoteFile> = all_matched.iter().filter(|f| in_scope_ts(f.mtime_secs, self.timeline_scope)).cloned().collect();
        let groups = group_by_day(&scoped_files, now_ts);
        if groups.is_empty() {
            ui.add_space(50.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("这个时间范围里还没有照片").size(15.0).color(TEXT_MAIN));
                ui.add_space(6.0);
                ui.label(RichText::new("可以返回全部时间或搜索其他关键词试试").size(12.0).color(TEXT_SUB));
            });
            return;
        }

        let mut distinct_years = BTreeSet::new();
        for g in &groups {
            distinct_years.insert(g.year);
        }
        let scrub_w = if distinct_years.len() >= 1 { 74.0 } else { 14.0 };

        let outer_rect = ui.available_rect_before_wrap();
        let list_rect = Rect::from_min_max(outer_rect.min, Pos2::new(outer_rect.right() - scrub_w, outer_rect.bottom()));
        let list_w = list_rect.width().max(120.0);
        let gap = 6.0_f32;
        let header_h = 58.0_f32;
        let section_pad = 8.0_f32;
        let cols = ((list_w / (self.photo_grid + gap)).floor() as usize).clamp(2, 12);
        let tile_w = ((list_w - (cols as f32 - 1.0) * gap) / cols as f32).floor().max(60.0);
        let row_h = tile_w + gap;

        let mut blocks = Vec::with_capacity(groups.len());
        let mut year_marks: Vec<(i32, f32)> = Vec::new();
        let mut month_ticks: Vec<f32> = Vec::new();
        let mut last_year: Option<i32> = None;
        let mut y_cur = 0.0_f32;
        for g in groups {
            if last_year != Some(g.year) {
                year_marks.push((g.year, y_cur));
                last_year = Some(g.year);
            }
            month_ticks.push(y_cur + header_h * 0.5);
            let num_rows = (g.files.len() + cols - 1) / cols;
            let end_y = y_cur + header_h + num_rows as f32 * row_h + section_pad;
            blocks.push(DayBlock { group: g, top_y: y_cur, grid_y: y_cur + header_h, num_rows, end_y });
            y_cur = end_y;
        }
        let total_h = y_cur.max(1.0);

        let flat_paths_ordered: Vec<String> = blocks.iter().flat_map(|b| b.group.files.iter().map(|f| f.path.clone())).collect();
        if self.select_all_requested {
            self.select_all_requested = false;
            self.selected_files = flat_paths_ordered.iter().cloned().collect();
            self.select_anchor = flat_paths_ordered.last().cloned();
        }
        let mut selected = self.selected_files.clone();
        let mut anchor = self.select_anchor.clone();
        let mut all_tl_rects: Vec<(String, Rect)> = Vec::with_capacity(flat_paths_ordered.len());
        let mut tl_cb_rects: Vec<Rect> = Vec::with_capacity(flat_paths_ordered.len());
        let mut preview_flat: Option<(Vec<String>, usize)> = None;
        let mut export_now: Vec<RemoteFile> = Vec::new();
        let mut delete_now: Option<RemoteFile> = None;
        let mut select_day_idx: Option<usize> = None;
        let mut request_jump: Option<f32> = None;

        let tl_edge = self.marquee_edge_scroll(ui.ctx(), list_rect);
        let tl_prev_off = self.marquee_cur_scroll;
        let tl_max_off = (total_h - list_rect.height()).max(0.0);
        let cur_y = ui.allocate_ui_at_rect(list_rect, |ui| {
            let mut sa = egui::ScrollArea::vertical()
                .id_salt("photo_timeline_day_scroll")
                .auto_shrink([false, false])
                .drag_to_scroll(false);
            if let Some(off) = self.timeline_jump_to.take() {
                sa = sa.vertical_scroll_offset(off);
            } else if let Some(off) = jump_to.take() {
                sa = sa.vertical_scroll_offset(off);
            } else if tl_edge != 0.0 {
                sa = sa.vertical_scroll_offset((tl_prev_off + tl_edge).clamp(0.0, tl_max_off));
            }
            sa.show_viewport(ui, |ui, viewport| {
                let origin = ui.cursor().min;
                let view_top = viewport.min.y;
                let view_bottom = viewport.max.y;
                let grid_w = (cols as f32 * tile_w) + (cols as f32 - 1.0) * gap;
                let origin_x = origin.x + ((list_w - grid_w) * 0.5).max(0.0);

                for b in &blocks {
                    for row in 0..b.num_rows {
                        let row_top_local = b.grid_y + row as f32 * row_h;
                        for col in 0..cols {
                            let idx_in_day = row * cols + col;
                            if idx_in_day >= b.group.files.len() { break; }
                            let tx = origin_x + col as f32 * (tile_w + gap);
                            let t_rect = Rect::from_min_size(Pos2::new(tx, origin.y + row_top_local), Vec2::new(tile_w, tile_w));
                            all_tl_rects.push((b.group.files[idx_in_day].path.clone(), t_rect));
                            let cb_center = Pos2::new(t_rect.right() - 15.0, t_rect.top() + 15.0);
                            tl_cb_rects.push(Rect::from_center_size(cb_center, Vec2::new(CHECK_RADIUS * 2.6, CHECK_RADIUS * 2.6)));
                        }
                    }
                }

                for (bi, b) in blocks.iter().enumerate() {
                    if b.end_y < view_top - 160.0 || b.top_y > view_bottom + 160.0 {
                        continue;
                    }
                    let h_top = origin.y + b.top_y;
                    let hdr_rect = Rect::from_min_size(Pos2::new(origin_x, h_top), Vec2::new(grid_w, header_h));
                    let count = b.group.files.len();
                    let day_all_sel = !b.group.files.is_empty() && b.group.files.iter().all(|f| selected.contains(&f.path));

                    let title_pos = Pos2::new(hdr_rect.left() + 4.0, hdr_rect.top() + 15.0);
                    ui.painter().text(title_pos, egui::Align2::LEFT_CENTER, &b.group.title, egui::FontId::proportional(19.0), TEXT_MAIN);
                    let title_w = ui.painter().layout(b.group.title.clone(), egui::FontId::proportional(19.0), TEXT_MAIN, f32::INFINITY).size().x;
                    ui.painter().text(Pos2::new(title_pos.x + title_w + 12.0, hdr_rect.top() + 16.0), egui::Align2::LEFT_CENTER, &b.group.subtitle, egui::FontId::proportional(12.5), TEXT_SUB);
                    ui.painter().text(Pos2::new(title_pos.x + title_w + 12.0, hdr_rect.top() + 35.0), egui::Align2::LEFT_CENTER, format!("{} 张", count), egui::FontId::proportional(11.5), ACCENT_TEXT);

                    let sel_btn_rect = Rect::from_min_size(Pos2::new(hdr_rect.right() - 92.0, hdr_rect.top() + 12.0), Vec2::new(86.0, 32.0));
                    let sb = ui.put(sel_btn_rect, egui::Button::new(RichText::new(if day_all_sel { "✓ 取消本日" } else { "选择本日" }).size(12.0).color(if day_all_sel { ACCENT_TEXT } else { TEXT_SUB })).fill(if day_all_sel { ACCENT_BG } else { Color32::TRANSPARENT }).stroke(Stroke::NONE).corner_radius(8));
                    if sb.clicked() {
                        select_day_idx = Some(bi);
                    }

                    let hdr_divider = Rect::from_min_size(Pos2::new(hdr_rect.left(), hdr_rect.bottom() - 1.0), Vec2::new(grid_w, 1.0));
                    ui.painter().rect_filled(hdr_divider, 0.0, Color32::from_rgb(235, 237, 241));

                    for row in 0..b.num_rows {
                        let row_top_local = b.grid_y + row as f32 * row_h;
                        if row_top_local + tile_w < view_top - 120.0 || row_top_local > view_bottom + 120.0 {
                            continue;
                        }
                        let row_top_screen = origin.y + row_top_local;
                        for col in 0..cols {
                            let idx_in_day = row * cols + col;
                            if idx_in_day >= b.group.files.len() {
                                break;
                            }
                            let f = &b.group.files[idx_in_day];
                            let tx = origin_x + col as f32 * (tile_w + gap);
                            let t_rect = Rect::from_min_size(Pos2::new(tx, row_top_screen), Vec2::new(tile_w, tile_w));
                            let is_sel = selected.contains(&f.path);
                            let wid = ui.make_persistent_id(("tl_day_photo", &f.path));
                            let resp = ui.interact(t_rect, wid, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                            if is_sel {
                                ui.painter().rect_filled(t_rect.expand(2.0), 10, ACCENT);
                            }
                            self.paint_photo_content(ui, f, t_rect, 9, &serial);
                            if is_sel {
                                ui.painter().rect_stroke(t_rect, 9, Stroke::new(2.0, ACCENT), egui::StrokeKind::Inside);
                            } else if resp.hovered() {
                                ui.painter().rect_stroke(t_rect, 9, Stroke::new(1.5, Color32::from_rgba_unmultiplied(255, 255, 255, 200)), egui::StrokeKind::Inside);
                            }

                            let cb_center = Pos2::new(t_rect.right() - 15.0, t_rect.top() + 15.0);
                            let cb_rect = Rect::from_center_size(cb_center, Vec2::new(CHECK_RADIUS * 2.6, CHECK_RADIUS * 2.6));
                            if is_sel || resp.hovered() || !selected.is_empty() {
                                paint_check_badge(ui, cb_center, is_sel);
                            }

                            let over_cb = ui.ctx().pointer_interact_pos().map(|p| cb_rect.contains(p)).unwrap_or(false);
                            if resp.clicked() {
                                let (ctrl, shift) = ui.input(|i| (i.modifiers.ctrl, i.modifiers.shift));
                                if over_cb {
                                    toggle_local_sel(&mut selected, &f.path);
                                    anchor = Some(f.path.clone());
                                } else if ctrl || shift {
                                    selection::apply_click(&mut selected, &mut anchor, &flat_paths_ordered, &f.path, ctrl, shift);
                                } else {
                                    let flat_idx = blocks.iter().take(bi).map(|bb| bb.group.files.len()).sum::<usize>() + idx_in_day;
                                    preview_flat = Some((flat_paths_ordered.clone(), flat_idx));
                                }
                            }
                            if resp.clicked_by(egui::PointerButton::Secondary) && !selected.contains(&f.path) {
                                selected.clear();
                                selected.insert(f.path.clone());
                                anchor = Some(f.path.clone());
                            }

                            let f_clone = f.clone();
                            let flat_idx_pre = blocks.iter().take(bi).map(|bb| bb.group.files.len()).sum::<usize>() + idx_in_day;
                            resp.context_menu(|ui| {
                                let sel_now = selected.contains(&f_clone.path);
                                if ui.button("预览大图").clicked() {
                                    preview_flat = Some((flat_paths_ordered.clone(), flat_idx_pre));
                                    ui.close_menu();
                                }
                                if ui.button("导出到 Windows").clicked() {
                                    export_now = if sel_now { self.photos.iter().filter(|x| selected.contains(&x.path)).cloned().collect() } else { vec![f_clone.clone()] };
                                    ui.close_menu();
                                }
                                if ui.button("复制文件路径").clicked() {
                                    ui.ctx().copy_text(f_clone.path.clone());
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button("删除 (Del)").clicked() {
                                    delete_now = Some(f_clone.clone());
                                    ui.close_menu();
                                }
                            });
                        }
                    }
                }
                let _ = ui.advance_cursor_after_rect(Rect::from_min_size(origin, Vec2::new(list_w, total_h)));
            }).state.offset.y
        }).inner;
        self.marquee_cur_scroll = cur_y;

        // Right-side timeline year scrubber
        let scrub_rect = Rect::from_min_max(
            Pos2::new(outer_rect.right() - scrub_w + 4.0, outer_rect.top()),
            outer_rect.right_bottom(),
        );
        let track_x = scrub_rect.left() + 18.0;
        let track_top = scrub_rect.top() + 12.0;
        let track_h = (scrub_rect.height() - 24.0).max(24.0);

        ui.painter().line_segment([Pos2::new(track_x, track_top), Pos2::new(track_x, track_top + track_h)], Stroke::new(2.0, Color32::from_rgb(226, 229, 236)));

        let view_h = list_rect.height();
        let max_off = (total_h - view_h).max(0.0);

        for ty in &month_ticks {
            let py = track_top + (ty / total_h).clamp(0.0, 1.0) * track_h;
            ui.painter().circle_filled(Pos2::new(track_x, py), 2.2, Color32::from_rgb(198, 203, 212));
        }

        let mut cur_year = year_marks[0].0;
        for (yr, yy) in &year_marks {
            if *yy <= cur_y + 60.0 {
                cur_year = *yr;
            }
            let py = track_top + (yy / total_h).clamp(0.0, 1.0) * track_h;
            let is_cur = *yr == cur_year;
            ui.painter().circle_filled(Pos2::new(track_x, py), 3.8, if is_cur { ACCENT } else { Color32::from_rgb(150, 156, 168) });
            ui.painter().text(
                Pos2::new(track_x + 8.0, py),
                egui::Align2::LEFT_CENTER,
                format!("{}", yr),
                egui::FontId::proportional(11.5),
                if is_cur { ACCENT_TEXT } else { TEXT_SUB },
            );
        }

        let scrub_inter = ui.interact(scrub_rect, ui.make_persistent_id("timeline_year_scrub"), Sense::click_and_drag());
        let show_bubble = scrub_inter.dragged() || (scrub_inter.hovered() && scrub_inter.rect.contains(ui.ctx().pointer_hover_pos().unwrap_or(Pos2::ZERO)));
        if let Some(pos) = scrub_inter.interact_pointer_pos().or_else(|| ui.ctx().pointer_hover_pos()) {
            let frac = ((pos.y - track_top) / track_h).clamp(0.0, 1.0);
            let content_probe = frac * total_h;
            if scrub_inter.clicked() || scrub_inter.dragged() {
                let target = (content_probe - view_h * 0.25).clamp(0.0, max_off);
                request_jump = Some(target);
            }
            if show_bubble {
                if let Some(b) = blocks.iter().find(|b| content_probe >= b.top_y && content_probe < b.end_y) {
                    let bubble_text = format!("{}年{}月{}日", b.group.year, b.group.month, b.group.day);
                    let bp = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.make_persistent_id("tl_scrub_bubble")));
                    let tw = bp.layout(bubble_text.clone(), egui::FontId::proportional(13.0), Color32::WHITE, f32::INFINITY).size().x;
                    let bw = tw + 28.0;
                    let bh = 34.0;
                    let bx = scrub_rect.left() - bw - 10.0;
                    let by = (pos.y - bh * 0.5).clamp(outer_rect.top() + 2.0, outer_rect.bottom() - bh - 2.0);
                    let br = Rect::from_min_size(Pos2::new(bx, by), Vec2::new(bw, bh));
                    bp.rect_filled(br, 17.0, Color32::from_rgba_unmultiplied(42, 45, 54, 232));
                    bp.text(br.center(), egui::Align2::CENTER_CENTER, &bubble_text, egui::FontId::proportional(13.0), Color32::WHITE);
                }
            }
        }

        if let Some(bi) = select_day_idx {
            let gfiles = &blocks[bi].group.files;
            let all_in = gfiles.iter().all(|f| selected.contains(&f.path));
            if all_in {
                for f in gfiles {
                    selected.remove(&f.path);
                }
            } else {
                for f in gfiles {
                    selected.insert(f.path.clone());
                }
            }
        }

        self.selected_files = selected;
        self.select_anchor = anchor;
        let _ = self.update_marquee(ui.ctx(), list_rect, &all_tl_rects, MarqueeStart::Anywhere, &tl_cb_rects);

        if let Some(off) = request_jump {
            self.timeline_jump_to = Some(off);
        } else if let Some(off) = jump_to {
            self.timeline_jump_to = Some(off);
        }
        if let Some((paths, idx)) = preview_flat {
            self.open_preview(paths, idx);
        }
        if !export_now.is_empty() {
            self.export_files(export_now);
        }
        if let Some(f) = delete_now {
            self.request_delete_files(vec![f]);
        }
    }

    fn render_timeline_months(&mut self, ui: &mut egui::Ui, all_matched: &[RemoteFile], scope: Option<(i32, u32)>, serial: &str) {
        let scoped: Vec<RemoteFile> = all_matched.iter().filter(|f| in_scope_ts(f.mtime_secs, scope)).cloned().collect();
        let months = group_by_month(&scoped);
        if months.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.label(RichText::new("这里还没有照片").size(14.0).color(TEXT_SUB));
            });
            return;
        }

        let avail_w = ui.available_width().max(240.0);
        let card_w = ((avail_w / 2.2).floor() as f32).clamp(280.0, 480.0);
        let cols = ((avail_w / (card_w + 14.0)).floor() as usize).max(1);
        let card_h = 248.0_f32;
        let num_rows = (months.len() + cols - 1) / cols;
        let mut chosen: Option<(i32, u32)> = None;

        ui.allocate_ui_with_layout(Vec2::new(avail_w, ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, card_h + 14.0, num_rows, |ui, rows| {
                for r in rows {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        for c in 0..cols {
                            let i = r * cols + c;
                            if i >= months.len() {
                                break;
                            }
                            let m = &months[i];
                            let (rect, resp0) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                            let resp = resp0.on_hover_cursor(egui::CursorIcon::PointingHand);
                            ui.painter().rect_filled(rect, 12, Color32::WHITE);
                            ui.painter().rect_stroke(rect, 12, Stroke::new(1.0, if resp.hovered() { Color32::from_rgb(245, 206, 124) } else { BORDER }), egui::StrokeKind::Inside);

                            ui.painter().text(Pos2::new(rect.left() + 16.0, rect.top() + 24.0), egui::Align2::LEFT_CENTER, format!("{}年{}月", m.year, m.month), egui::FontId::proportional(16.5), TEXT_MAIN);
                            ui.painter().text(Pos2::new(rect.right() - 18.0, rect.top() + 24.0), egui::Align2::RIGHT_CENTER, format!("{} 张  ›", m.files.len()), egui::FontId::proportional(12.0), ACCENT_TEXT);

                            let mosaic_rect = Rect::from_min_max(Pos2::new(rect.left() + 14.0, rect.top() + 46.0), Pos2::new(rect.right() - 14.0, rect.bottom() - 14.0));
                            self.paint_mosaic3(ui, &m.files, mosaic_rect, serial);

                            if resp.clicked() {
                                chosen = Some((m.year, m.month));
                            }
                        }
                    });
                    ui.add_space(14.0);
                }
            });
        });

        if let Some((y, m)) = chosen {
            self.thumbs.cancel_pending();
            self.timeline_scope = Some((y, m));
            self.timeline_scale = 0;
            self.timeline_jump_to = Some(0.0);
        }
    }

    fn render_timeline_years(&mut self, ui: &mut egui::Ui, all_matched: &[RemoteFile], serial: &str) {
        let years = group_by_year(all_matched);
        if years.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.label(RichText::new("这里还没有照片").size(14.0).color(TEXT_SUB));
            });
            return;
        }

        let avail_w = ui.available_width().max(240.0);
        let card_w = ((avail_w / 2.2).floor() as f32).clamp(300.0, 520.0);
        let cols = ((avail_w / (card_w + 16.0)).floor() as usize).max(1);
        let card_h = 256.0_f32;
        let num_rows = (years.len() + cols - 1) / cols;
        let mut chosen: Option<i32> = None;

        ui.allocate_ui_with_layout(Vec2::new(avail_w, ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, card_h + 16.0, num_rows, |ui, rows| {
                for r in rows {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        for c in 0..cols {
                            let i = r * cols + c;
                            if i >= years.len() {
                                break;
                            }
                            let yg = &years[i];
                            let (rect, resp0) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                            let resp = resp0.on_hover_cursor(egui::CursorIcon::PointingHand);
                            ui.painter().rect_filled(rect, 12, Color32::WHITE);
                            ui.painter().rect_stroke(rect, 12, Stroke::new(1.0, if resp.hovered() { Color32::from_rgb(245, 206, 124) } else { BORDER }), egui::StrokeKind::Inside);

                            ui.painter().text(Pos2::new(rect.left() + 18.0, rect.top() + 26.0), egui::Align2::LEFT_CENTER, format!("{}", yg.year), egui::FontId::proportional(25.0), TEXT_MAIN);
                            ui.painter().text(Pos2::new(rect.right() - 18.0, rect.top() + 26.0), egui::Align2::RIGHT_CENTER, format!("{} 张照片 · {} 个月  ›", yg.files.len(), yg.month_count), egui::FontId::proportional(12.0), ACCENT_TEXT);

                            let mosaic_rect = Rect::from_min_max(Pos2::new(rect.left() + 16.0, rect.top() + 54.0), Pos2::new(rect.right() - 16.0, rect.bottom() - 16.0));
                            self.paint_mosaic3(ui, &yg.files, mosaic_rect, serial);

                            if resp.clicked() {
                                chosen = Some(yg.year);
                            }
                        }
                    });
                    ui.add_space(16.0);
                }
            });
        });

        if let Some(y) = chosen {
            self.thumbs.cancel_pending();
            self.timeline_scope = Some((y, 0));
            self.timeline_scale = 0;
            self.timeline_jump_to = Some(0.0);
        }
    }

    fn render_album_grid(&mut self, ui: &mut egui::Ui) {
        let mut groups: BTreeMap<String, Vec<RemoteFile>> = BTreeMap::new();
        for f in &self.photos {
            if self.photo_album_filter.is_none() {
                groups.entry(parent_remote(&f.path)).or_default().push(f.clone());
            }
        }
        let mut albums: Vec<(String, String, usize, Vec<RemoteFile>)> = Vec::new();
        for (dir, mut files) in groups {
            files.sort_by(|a, b| b.mtime_secs.cmp(&a.mtime_secs));
            let name = dir.rsplit('/').next().unwrap_or(&dir).to_string();
            let count = files.len();
            albums.push((dir, name, count, files));
        }
        albums.sort_by(|a, b| b.3.first().map(|f| f.mtime_secs).unwrap_or(0).cmp(&a.3.first().map(|f| f.mtime_secs).unwrap_or(0)));

        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("所有相册 · 共 {} 个", albums.len())).size(13.0).color(TEXT_SUB));
        });
        ui.add_space(10.0);
        if albums.is_empty() {
            ui.label(RichText::new("暂无相册").color(TEXT_SUB));
            return;
        }
        let serial = self.selected_serial.clone().unwrap_or_default();
        let mut chosen: Option<String> = None;
        let card_w = 214.0_f32;
        let card_h = 244.0_f32;
        let avail_w = ui.available_width().max(240.0);
        let cols = ((avail_w / (card_w + 14.0)).floor() as usize).max(1);
        let rows = (albums.len() + cols - 1) / cols;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, card_h + 14.0, rows, |ui, range| {
            for r in range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    for c in 0..cols {
                        let i = r * cols + c;
                        if i >= albums.len() {
                            break;
                        }
                        let (dir, name, count, files) = &albums[i];
                        let (rect, resp0) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                            let resp = resp0.on_hover_cursor(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(rect, 12, Color32::WHITE);
                        ui.painter().rect_stroke(rect, 12, Stroke::new(1.0, if resp.hovered() { Color32::from_rgb(245, 206, 124) } else { BORDER }), egui::StrokeKind::Inside);
                        let img_rect = Rect::from_min_max(Pos2::new(rect.left() + 10.0, rect.top() + 10.0), Pos2::new(rect.right() - 10.0, rect.bottom() - 60.0));
                        self.paint_mosaic_slot(ui, files.first(), img_rect, &serial);

                        let pill_w = 52.0;
                        let pill = Rect::from_min_size(Pos2::new(img_rect.right() - pill_w - 8.0, img_rect.bottom() - 30.0), Vec2::new(pill_w, 22.0));
                        ui.painter().rect_filled(pill, 11.0, Color32::from_rgba_unmultiplied(25, 28, 35, 160));
                        ui.painter().text(pill.center(), egui::Align2::CENTER_CENTER, format!("{} 张", count), egui::FontId::proportional(11.0), Color32::WHITE);

                        ui.painter().text(Pos2::new(rect.left() + 14.0, rect.bottom() - 36.0), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(13.5), TEXT_MAIN);
                        if resp.clicked() {
                            chosen = Some(dir.clone());
                        }
                    }
                });
                ui.add_space(14.0);
            }
        });
        if let Some(dir) = chosen {
            self.thumbs.cancel_pending();
            self.photo_album_filter = Some(dir);
            self.selected_files.clear();
        }
    }
}
