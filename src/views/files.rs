use crate::app::{format_ext_badge, HandShakerApp};
use crate::interaction::MarqueeStart;
use crate::model::{fmt_bytes, join_remote, parent_remote, sort_files, Category, RemoteFile};
use crate::views::{segmented_tabs, small_action_button, ACCENT, ACCENT_BG, ACCENT_TEXT, BORDER, TEXT_MAIN, TEXT_SUB};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};

impl HandShakerApp {
    pub fn render_files(&mut self, ui: &mut egui::Ui) {
        let mut pool: Vec<RemoteFile> = {
            let q = self.search_text.trim().to_lowercase();
            self.file_entries.iter().filter(|f| q.is_empty() || f.name.to_lowercase().contains(&q)).cloned().collect()
        };
        sort_files(&mut pool, &self.sort_by);

        if self.select_all_requested {
            self.select_all_requested = false;
            self.apply_select_all(&pool);
        }


        let root = self.current_root().to_string();

        let mut navigate_to: Option<String> = None;
        ui.horizontal(|ui| {
            if small_action_button(ui, "← 上级", self.file_path != root).clicked() {
                let parent = parent_remote(&self.file_path);
                if parent.starts_with(&root) || parent == root {
                    navigate_to = Some(parent);
                } else {
                    navigate_to = Some(root.clone());
                }
            }
            if small_action_button(ui, "根目录", true).clicked() {
                navigate_to = Some(root.clone());
            }
            if small_action_button(ui, "刷新", true).clicked() {
                let p = self.file_path.clone();
                self.load_file_dir(&p);
            }
            ui.separator();
            let cur = self.file_path.trim_end_matches('/').to_string();
            let rel = cur.strip_prefix(&root).unwrap_or("").trim_matches('/');
            let mut acc = root.clone();
            let seg_root_label = if self.category == Category::Download { "下载" } else { "手机" };
            let root_btn = egui::Button::new(RichText::new(seg_root_label).size(12.0).color(ACCENT_TEXT)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE);
            if ui.add(root_btn).clicked() {
                navigate_to = Some(root.clone());
            }
            if !rel.is_empty() {
                for part in rel.split('/') {
                    ui.label(RichText::new("›").size(12.0).color(TEXT_SUB));
                    acc = join_remote(&acc, part);
                    let btn = egui::Button::new(RichText::new(part).size(12.0).color(ACCENT_TEXT)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE);
                    if ui.add(btn).clicked() {
                        navigate_to = Some(acc.clone());
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if small_action_button(ui, "搜索文件名", !self.search_text.is_empty()).clicked() {
                    self.search_text.clear();
                }
                ui.add(egui::TextEdit::singleline(&mut self.search_text).desired_width(150.0).hint_text("筛选当前目录..."));
            });
        });
        if let Some(to) = navigate_to {
            self.load_file_dir(&to);
            return;
        }

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("路径:").size(12.0).color(TEXT_SUB));
            let te = ui.add(egui::TextEdit::singleline(&mut self.file_path_input).desired_width(240.0));
            if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let p = self.file_path_input.clone();
                self.load_file_dir(&p);
            }
            let sel = self.selected_from(&self.file_entries);
            let can_paste = self.file_clipboard.as_ref().map(|c| Some(&c.serial) == self.selected_serial.as_ref()).unwrap_or(false);
            if small_action_button(ui, "导入文件", true).clicked() {
                if let Some(files) = rfd::FileDialog::new().pick_files() {
                    self.import_local_files(files, self.file_path.clone());
                }
            }
            if small_action_button(ui, "新建文件夹", true).clicked() {
                let dir = self.file_path.clone();
                self.run_input_dialog_new_folder(&dir);
            }
            ui.separator();
            if small_action_button(ui, "复制", !sel.is_empty()).clicked() {
                self.copy_cut_files(sel.clone(), false);
            }
            if small_action_button(ui, "剪切", !sel.is_empty()).clicked() {
                self.copy_cut_files(sel.clone(), true);
            }
            if small_action_button(ui, "粘贴", can_paste).clicked() {
                let dir = self.file_path.clone();
                self.paste_clipboard_into(&dir);
            }
            ui.separator();
            if small_action_button(ui, "导出选中", !sel.is_empty()).clicked() {
                self.export_files(sel.clone());
            }
            if small_action_button(ui, "重命名", sel.len() == 1).clicked() {
                if let Some(f) = sel.first() {
                    self.run_input_dialog_rename(f);
                }
            }
            if small_action_button(ui, "删除", !sel.is_empty()).clicked() {
                self.request_delete_files(sel.clone());
            }
            ui.separator();
            let mut mode = if self.file_view_grid { 1 } else { 0 };
            if segmented_tabs(ui, &["列表", "图标"], &mut mode, 30.0) {
                self.file_view_grid = mode == 1;
            }
        });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let q = self.search_text.trim().to_lowercase();
            let shown = self.file_entries.iter().filter(|f| q.is_empty() || f.name.to_lowercase().contains(&q)).count();
            ui.label(RichText::new(format!("{}   ·   显示 {} / {} 项", self.file_path, shown, self.file_entries.len())).size(11.5).color(TEXT_SUB));
            if self.file_loading {
                ui.label(RichText::new("读取中...").size(11.5).color(ACCENT_TEXT));
            }
            if let Some(fc) = &self.file_clipboard {
                ui.label(
                    RichText::new(format!("· 剪贴板：{} {} 项（Ctrl+V 粘贴）", if fc.cut { "已剪切" } else { "已复制" }, fc.files.len()))
                        .size(11.0)
                        .color(ACCENT_TEXT)
                        .strong(),
                );
            }
            ui.label(RichText::new("框选拖动 · Ctrl+C/X/V 复制剪切粘贴 · Shift 连选 · Del 删除").size(11.0).color(TEXT_SUB));
        });
        ui.add_space(4.0);

        if self.file_view_grid {
            self.render_files_grid(ui, &pool);
        } else {
            self.render_files_list(ui, &pool);
        }
    }

    fn folder_icon_key(&self, f: &RemoteFile) -> &'static str {
        let n = f.name.to_lowercase();
        if n == "dcim" { "folder_camera" } else if n.contains("picture") { "folder_photo" } else if n.contains("download") { "folder_download" } else if n.contains("music") { "folder_music" } else { "folder" }
    }

    fn is_cut_dimmed(&self, path: &str) -> bool {
        self.file_clipboard.as_ref().map(|c| c.cut && c.files.iter().any(|x| x.path == path)).unwrap_or(false)
    }

    fn context_copy_cut_paste_items(&self, ui: &mut egui::Ui, f: &RemoteFile, sel_now: bool, pool: &[RemoteFile], cc_req: &mut Option<(bool, Vec<RemoteFile>)>, paste_req: &mut Option<String>) {
        let op_files = || -> Vec<RemoteFile> {
            if sel_now {
                pool.iter().filter(|x| self.selected_files.contains(&x.path)).cloned().collect()
            } else {
                vec![f.clone()]
            }
        };
        if ui.button("复制 (Ctrl+C)").clicked() {
            *cc_req = Some((false, op_files()));
            ui.close_menu();
        }
        if ui.button("剪切 (Ctrl+X)").clicked() {
            *cc_req = Some((true, op_files()));
            ui.close_menu();
        }
        if let Some(fc) = &self.file_clipboard {
            if fc.serial.as_str() == self.serial().unwrap_or("") {
                if ui.button(if f.is_dir { "粘贴到此文件夹内" } else { "粘贴到当前目录" }).clicked() {
                    *paste_req = Some(if f.is_dir { f.path.clone() } else { parent_remote(&f.path) });
                    ui.close_menu();
                }
            }
        }
    }

    fn render_files_list(&mut self, ui: &mut egui::Ui, pool: &[RemoteFile]) {
        let row_h = 34.0;
        let (hrect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
        ui.painter().rect_filled(hrect, 6, Color32::from_rgb(240, 242, 247));
        ui.painter().text(Pos2::new(hrect.left() + 32.0, hrect.top() + 5.0), egui::Align2::LEFT_TOP, "名称", egui::FontId::proportional(11.5), TEXT_SUB);
        ui.painter().text(Pos2::new(hrect.right() - 380.0, hrect.top() + 5.0), egui::Align2::LEFT_TOP, "种类", egui::FontId::proportional(11.5), TEXT_SUB);
        ui.painter().text(Pos2::new(hrect.right() - 270.0, hrect.top() + 5.0), egui::Align2::LEFT_TOP, "大小", egui::FontId::proportional(11.5), TEXT_SUB);
        ui.painter().text(Pos2::new(hrect.right() - 150.0, hrect.top() + 5.0), egui::Align2::LEFT_TOP, "修改日期", egui::FontId::proportional(11.5), TEXT_SUB);
        let avail_w = hrect.width();

        if pool.is_empty() {
            ui.label(RichText::new("空目录或无匹配项").size(12.5).color(TEXT_SUB));
            return;
        }

        let outer_avail = ui.available_rect_before_wrap();
        let total_h = pool.len() as f32 * row_h;
        let edge_delta = self.marquee_edge_scroll(ui.ctx(), outer_avail);
        let mut sa = egui::ScrollArea::vertical().auto_shrink([false, false]).drag_to_scroll(false);
        if edge_delta != 0.0 {
            let max_off = (total_h - outer_avail.height()).max(0.0);
            sa = sa.vertical_scroll_offset((self.marquee_cur_scroll + edge_delta).clamp(0.0, max_off));
        }

        let ordered_paths: Vec<String> = pool.iter().map(|f| f.path.clone()).collect();
        let mut enter_dir: Option<String> = None;
        let mut open_file: Option<(String, String)> = None;
        let mut rename_file: Option<RemoteFile> = None;
        let mut export_files: Vec<RemoteFile> = Vec::new();
        let mut delete_files: Vec<RemoteFile> = Vec::new();
        let mut cc_req: Option<(bool, Vec<RemoteFile>)> = None;
        let mut paste_req: Option<String> = None;
        let mut all_rects: Vec<(String, Rect)> = Vec::with_capacity(pool.len());

        let sa_out = sa.show_viewport(ui, |ui, viewport| {
            let origin = ui.cursor().min;
            for (i, f) in pool.iter().enumerate() {
                all_rects.push((
                    f.path.clone(),
                    Rect::from_min_size(Pos2::new(origin.x, origin.y + i as f32 * row_h), Vec2::new(avail_w, row_h - 1.0)),
                ));
            }
            let view_top = viewport.min.y;
            let view_bottom = viewport.max.y;
            for i in 0..pool.len() {
                let top_local = i as f32 * row_h;
                if top_local + row_h < view_top || top_local > view_bottom {
                    continue;
                }
                let f = &pool[i];
                let rect = all_rects[i].1;
                let sel = self.selected_files.contains(&f.path);
                let cut_dim = self.is_cut_dimmed(&f.path);
                let wid = ui.make_persistent_id(("files_list_row", &f.path));
                let resp = ui.interact(rect, wid, Sense::click());

                ui.painter().rect_filled(rect, 6, if sel { ACCENT_BG } else if resp.hovered() { Color32::from_rgb(243, 245, 250) } else if cut_dim { Color32::from_rgb(248, 249, 252) } else { Color32::WHITE });
                if sel {
                    ui.painter().rect_stroke(rect, 6, Stroke::new(1.0, Color32::from_rgb(245, 206, 130)), egui::StrokeKind::Inside);
                }
                if f.is_dir {
                    let key = self.folder_icon_key(f);
                    self.icons.paint(ui, key, Rect::from_center_size(rect.left_center() + Vec2::new(18.0, 0.0), Vec2::new(24.0, 24.0)));
                } else {
                    self.draw_ext_badge(ui, rect.left_center() + Vec2::new(18.0, 0.0), f);
                }
                let max_name = ((avail_w - 430.0) / 8.0).max(12.0) as usize;
                let name = if f.name.chars().count() > max_name {
                    format!("{}…", f.name.chars().take(max_name - 1).collect::<String>())
                } else { f.name.clone() };
                ui.painter().text(Pos2::new(rect.left() + 34.0, rect.top() + 8.0), egui::Align2::LEFT_TOP, name, egui::FontId::proportional(12.5), if cut_dim { TEXT_SUB } else { TEXT_MAIN });
                ui.painter().text(Pos2::new(rect.right() - 380.0, rect.top() + 8.0), egui::Align2::LEFT_TOP, if f.is_dir { "文件夹".to_string() } else { format_ext_badge(f) }, egui::FontId::proportional(11.5), TEXT_SUB);
                ui.painter().text(Pos2::new(rect.right() - 270.0, rect.top() + 8.0), egui::Align2::LEFT_TOP, if f.is_dir { "-".into() } else { fmt_bytes(f.size) }, egui::FontId::proportional(11.5), TEXT_SUB);
                ui.painter().text(Pos2::new(rect.right() - 150.0, rect.top() + 8.0), egui::Align2::LEFT_TOP, f.date_string(), egui::FontId::proportional(11.5), TEXT_SUB);

                if resp.double_clicked() {
                    if f.is_dir { enter_dir = Some(f.path.clone()); } else { open_file = Some((f.path.clone(), f.name.clone())); }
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
                    if ui.button(if f_clone.is_dir { "打开文件夹" } else { "在电脑打开" }).clicked() {
                        if f_clone.is_dir { enter_dir = Some(f_clone.path.clone()); } else { open_file = Some((f_clone.path.clone(), f_clone.name.clone())); }
                        ui.close_menu();
                    }
                    ui.separator();
                    self.context_copy_cut_paste_items(ui, &f_clone, sel_now, pool, &mut cc_req, &mut paste_req);
                    if ui.button("导出到 Windows").clicked() {
                        export_files = if sel_now { pool.iter().filter(|x| self.selected_files.contains(&x.path)).cloned().collect() } else { vec![f_clone.clone()] };
                        ui.close_menu();
                    }
                    if ui.button("重命名").clicked() {
                        rename_file = Some(f_clone.clone());
                        ui.close_menu();
                    }
                    if ui.button("复制完整路径").clicked() {
                        ui.ctx().copy_text(f_clone.path.clone());
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("删除 (Del)").clicked() {
                        delete_files = if sel_now { pool.iter().filter(|x| self.selected_files.contains(&x.path)).cloned().collect() } else { vec![f_clone.clone()] };
                        ui.close_menu();
                    }
                });
            }
            ui.advance_cursor_after_rect(Rect::from_min_size(origin, Vec2::new(avail_w, total_h)));
            Rect::from_min_max(Pos2::new(origin.x, origin.y + view_top), Pos2::new(origin.x + avail_w, origin.y + view_bottom))
        });

        self.marquee_cur_scroll = sa_out.state.offset.y;
        let view_rect = sa_out.inner;
        let _ = self.update_marquee(ui.ctx(), view_rect, &all_rects, MarqueeStart::Anywhere, &[]);

        if let Some(d) = enter_dir { self.load_file_dir(&d); }
        if let Some((p, n)) = open_file { self.open_file_on_pc(&p, &n); }
        if let Some((cut_flag, fs)) = cc_req { self.copy_cut_files(fs, cut_flag); }
        if let Some(pd) = paste_req { self.paste_clipboard_into(&pd); }
        if let Some(f) = rename_file { self.run_input_dialog_rename(&f); }
        if !export_files.is_empty() { self.export_files(export_files); }
        if !delete_files.is_empty() { self.request_delete_files(delete_files); }
    }

    fn render_files_grid(&mut self, ui: &mut egui::Ui, pool: &[RemoteFile]) {
        if pool.is_empty() {
            ui.label(RichText::new("空目录或无匹配项").color(TEXT_SUB));
            return;
        }
        let card_w = 128.0;
        let card_h = 122.0;
        let stride_y = card_h + 10.0;
        let avail_w = ui.available_width();
        let cols = ((avail_w / (card_w + 10.0)).floor() as usize).max(1);
        let rows = (pool.len() + cols - 1) / cols;
        let ordered_paths: Vec<String> = pool.iter().map(|f| f.path.clone()).collect();

        let outer_avail = ui.available_rect_before_wrap();
        let total_h = rows as f32 * stride_y;
        let edge_delta = self.marquee_edge_scroll(ui.ctx(), outer_avail);
        let mut sa = egui::ScrollArea::vertical().auto_shrink([false, false]).drag_to_scroll(false);
        if edge_delta != 0.0 {
            let max_off = (total_h - outer_avail.height()).max(0.0);
            sa = sa.vertical_scroll_offset((self.marquee_cur_scroll + edge_delta).clamp(0.0, max_off));
        }

        let mut enter_dir: Option<String> = None;
        let mut open_file: Option<(String, String)> = None;
        let mut rename_file: Option<RemoteFile> = None;
        let mut export_files: Vec<RemoteFile> = Vec::new();
        let mut delete_files: Vec<RemoteFile> = Vec::new();
        let mut cc_req: Option<(bool, Vec<RemoteFile>)> = None;
        let mut paste_req: Option<String> = None;
        let mut all_rects: Vec<(String, Rect)> = Vec::with_capacity(pool.len());

        let sa_out = sa.show_viewport(ui, |ui, viewport| {
            let origin = ui.cursor().min;
            for idx in 0..pool.len() {
                let r = idx / cols;
                let c = idx % cols;
                all_rects.push((
                    pool[idx].path.clone(),
                    Rect::from_min_size(Pos2::new(origin.x + c as f32 * (card_w + 10.0), origin.y + r as f32 * stride_y), Vec2::new(card_w, card_h)),
                ));
            }
            let view_top = viewport.min.y;
            let view_bottom = viewport.max.y;
            let r_start = ((view_top / stride_y).floor() as usize).min(rows);
            let r_end = ((view_bottom / stride_y).ceil() as usize).saturating_add(1).min(rows);
            for r in r_start..r_end {
                for c in 0..cols {
                    let idx = r * cols + c;
                    if idx >= pool.len() { break; }
                    let f = &pool[idx];
                    let rect = all_rects[idx].1;
                    let sel = self.selected_files.contains(&f.path);
                    let cut_dim = self.is_cut_dimmed(&f.path);
                    let wid = ui.make_persistent_id(("files_grid_card", &f.path));
                    let resp = ui.interact(rect, wid, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui.painter().rect_filled(rect, 8, if sel { ACCENT_BG } else if resp.hovered() { Color32::from_rgb(246, 247, 252) } else if cut_dim { Color32::from_rgb(245, 246, 249) } else { Color32::WHITE });
                    ui.painter().rect_stroke(rect, 8, Stroke::new(1.0, if sel { ACCENT } else { BORDER }), egui::StrokeKind::Inside);
                    if f.is_dir {
                        let key = self.folder_icon_key(f);
                        self.icons.paint(ui, key, Rect::from_center_size(rect.center_top() + Vec2::new(0.0, 40.0), Vec2::new(52.0, 52.0)));
                    } else {
                        self.draw_ext_badge_big(ui, rect.center_top() + Vec2::new(0.0, 40.0), f);
                    }
                    if cut_dim {
                        ui.painter().rect_filled(rect.shrink(2.0), 6, Color32::from_rgba_unmultiplied(255, 255, 255, 115));
                    }
                    let name: String = if f.name.chars().count() > 11 { format!("{}…", f.name.chars().take(10).collect::<String>()) } else { f.name.clone() };
                    ui.painter().text(Pos2::new(rect.center().x, rect.bottom() - 38.0), egui::Align2::CENTER_CENTER, name, egui::FontId::proportional(11.5), if cut_dim { TEXT_SUB } else { TEXT_MAIN });
                    ui.painter().text(Pos2::new(rect.center().x, rect.bottom() - 18.0), egui::Align2::CENTER_CENTER, if f.is_dir { "文件夹".into() } else { fmt_bytes(f.size) }, egui::FontId::proportional(10.5), TEXT_SUB);

                    if resp.double_clicked() {
                        if f.is_dir { enter_dir = Some(f.path.clone()); } else { open_file = Some((f.path.clone(), f.name.clone())); }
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
                        if ui.button(if f_clone.is_dir { "打开文件夹" } else { "在电脑打开" }).clicked() {
                            if f_clone.is_dir { enter_dir = Some(f_clone.path.clone()); } else { open_file = Some((f_clone.path.clone(), f_clone.name.clone())); }
                            ui.close_menu();
                        }
                        ui.separator();
                        self.context_copy_cut_paste_items(ui, &f_clone, sel_now, pool, &mut cc_req, &mut paste_req);
                        if ui.button("导出到 Windows").clicked() {
                            export_files = if sel_now { pool.iter().filter(|x| self.selected_files.contains(&x.path)).cloned().collect() } else { vec![f_clone.clone()] };
                            ui.close_menu();
                        }
                        if ui.button("重命名").clicked() {
                            rename_file = Some(f_clone.clone());
                            ui.close_menu();
                        }
                        if ui.button("复制完整路径").clicked() {
                            ui.ctx().copy_text(f_clone.path.clone());
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("删除 (Del)").clicked() {
                            delete_files = if sel_now { pool.iter().filter(|x| self.selected_files.contains(&x.path)).cloned().collect() } else { vec![f_clone.clone()] };
                            ui.close_menu();
                        }
                    });
                }
            }
            ui.advance_cursor_after_rect(Rect::from_min_size(origin, Vec2::new(avail_w, total_h)));
            Rect::from_min_max(Pos2::new(origin.x, origin.y + view_top), Pos2::new(origin.x + avail_w, origin.y + view_bottom))
        });

        self.marquee_cur_scroll = sa_out.state.offset.y;
        let view_rect = sa_out.inner;
        let _ = self.update_marquee(ui.ctx(), view_rect, &all_rects, MarqueeStart::Anywhere, &[]);

        if let Some(d) = enter_dir { self.load_file_dir(&d); }
        if let Some((p, n)) = open_file { self.open_file_on_pc(&p, &n); }
        if let Some((cut_flag, fs)) = cc_req { self.copy_cut_files(fs, cut_flag); }
        if let Some(pd) = paste_req { self.paste_clipboard_into(&pd); }
        if let Some(f) = rename_file { self.run_input_dialog_rename(&f); }
        if !export_files.is_empty() { self.export_files(export_files); }
        if !delete_files.is_empty() { self.request_delete_files(delete_files); }
    }

    fn draw_ext_badge(&self, ui: &egui::Ui, center: Pos2, f: &RemoteFile) {
        let ext = f.extension();
        let col = match ext.as_str() {
            "jpg" | "jpeg" | "png" | "webp" => Color32::from_rgb(245, 192, 48),
            "mp4" | "mkv" | "mov" => Color32::from_rgb(90, 145, 235),
            "mp3" | "flac" | "wav" => Color32::from_rgb(232, 98, 88),
            "apk" => Color32::from_rgb(120, 186, 74),
            _ => Color32::from_rgb(150, 158, 170),
        };
        let r = Rect::from_center_size(center, Vec2::new(24.0, 24.0));
        ui.painter().rect_filled(r, 4, col);
        ui.painter().text(center, egui::Align2::CENTER_CENTER, &ext.chars().take(3).collect::<String>().to_uppercase(), egui::FontId::proportional(8.0), Color32::WHITE);
    }

    fn draw_ext_badge_big(&self, ui: &egui::Ui, center: Pos2, f: &RemoteFile) {
        let ext = f.extension();
        let col = match ext.as_str() {
            "jpg" | "jpeg" | "png" | "webp" => Color32::from_rgb(245, 192, 48),
            "mp4" | "mkv" | "mov" => Color32::from_rgb(90, 145, 235),
            "mp3" | "flac" | "wav" => Color32::from_rgb(232, 98, 88),
            "apk" => Color32::from_rgb(120, 186, 74),
            _ => Color32::from_rgb(150, 158, 170),
        };
        let r = Rect::from_center_size(center, Vec2::new(54.0, 56.0));
        ui.painter().rect_filled(r, 6, col);
        ui.painter().text(center, egui::Align2::CENTER_CENTER, &ext.chars().take(4).collect::<String>().to_uppercase(), egui::FontId::proportional(13.0), Color32::WHITE);
    }
}
