use crate::adb::{sh_quote, MediaKind};
use crate::app::{ConfirmAction, ConfirmDialog, HandShakerApp};
use crate::mirror::ControlCmd;
use crate::model::fmt_bytes;
use crate::views::{small_action_button, BORDER, TEXT_MAIN, TEXT_SUB};
use eframe::egui::{self, Color32, Pos2, RichText, Sense, Vec2};
use std::sync::atomic::Ordering;

impl HandShakerApp {
    pub fn render_apps(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("第三方应用管理").size(16.0).strong().color(TEXT_MAIN));
            ui.label(RichText::new("通过 ADB 包管理器操作，不依赖手机端客户端").size(12.0).color(TEXT_SUB));
        });
        ui.add_space(8.0);

        let q = self.search_text.trim().to_lowercase();
        let pool: Vec<_> = self.apps.iter().filter(|a| q.is_empty() || a.package.to_lowercase().contains(&q)).cloned().collect();

        ui.horizontal(|ui| {
            if small_action_button(ui, "刷新列表", true).clicked() {
                self.spawn_load_apps();
            }
            let selected = self.app_selected.clone();
            if small_action_button(ui, "启动应用", selected.is_some()).clicked() {
                if let Some(pkg) = &selected {
                    self.app_control(pkg, "launch");
                }
            }
            if small_action_button(ui, "强行停止", selected.is_some()).clicked() {
                if let Some(pkg) = &selected {
                    self.app_control(pkg, "stop");
                }
            }
            if small_action_button(ui, "导出 APK", selected.is_some()).clicked() {
                if let Some(pkg) = &selected {
                    self.export_apk(pkg);
                }
            }
            if small_action_button(ui, "卸载应用", selected.is_some()).clicked() {
                if let Some(pkg) = &selected {
                    self.confirm_dialog = Some(ConfirmDialog {
                        title: format!("确认卸载应用 {} 吗？", pkg),
                        body: "卸载后该应用在手机上的数据将被清除。".into(),
                        confirm_label: "卸载".into(),
                        action: ConfirmAction::UninstallApp(pkg.clone()),
                    });
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.search_text).desired_width(200.0).hint_text("搜索包名..."));
                if self.loading_apps {
                    ui.label(RichText::new("正在读取...").size(11.5).color(TEXT_SUB));
                } else {
                    ui.label(RichText::new(format!("共 {} 个", self.apps.len())).size(11.5).color(TEXT_SUB));
                }
            });
        });
        ui.add_space(8.0);

        let row_h = 44.0;
        let n = pool.len();
        let mut launch_pkg: Option<String> = None;
        let mut export_pkg: Option<String> = None;
        let mut uninstall_pkg: Option<String> = None;
        let avail_w = ui.available_width();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, n.max(1), |ui, range| {
            for i in range {
                if i >= n {
                    ui.label(RichText::new("暂无第三方应用").color(TEXT_SUB));
                    continue;
                }
                let a = &pool[i];
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail_w, row_h - 4.0), Sense::click());
                let sel = self.app_selected.as_deref() == Some(a.package.as_str());
                ui.painter().rect_filled(rect, 5, if sel { Color32::from_rgb(226, 238, 253) } else if resp.hovered() { Color32::from_rgb(245, 247, 250) } else { Color32::WHITE });
                let badge = egui::Rect::from_center_size(rect.left_center() + Vec2::new(24.0, 0.0), Vec2::new(28.0, 28.0));
                ui.painter().rect_filled(badge, 7, Color32::from_rgb(83, 116, 208));
                let initial = a.package.chars().find(|c| c.is_ascii_alphanumeric()).unwrap_or('A').to_ascii_uppercase().to_string();
                ui.painter().text(badge.center(), egui::Align2::CENTER_CENTER, initial, egui::FontId::proportional(14.0), Color32::WHITE);
                ui.painter().text(Pos2::new(rect.left() + 48.0, rect.top() + 7.0), egui::Align2::LEFT_TOP, &a.package, egui::FontId::proportional(13.0), TEXT_MAIN);
                let right_txt = if a.version.is_empty() { String::new() } else { format!("v{}", a.version) };
                ui.painter().text(Pos2::new(rect.right() - 16.0, rect.top() + 8.0), egui::Align2::RIGHT_TOP, right_txt, egui::FontId::proportional(11.5), TEXT_SUB);

                if resp.double_clicked() {
                    launch_pkg = Some(a.package.clone());
                } else if resp.clicked() {
                    self.app_selected = Some(a.package.clone());
                }
                resp.context_menu(|ui| {
                    if ui.button("启动应用").clicked() { launch_pkg = Some(a.package.clone()); ui.close_menu(); }
                    if ui.button("强行停止").clicked() { self.app_control(&a.package, "stop"); ui.close_menu(); }
                    if ui.button("导出 APK 到电脑").clicked() { export_pkg = Some(a.package.clone()); ui.close_menu(); }
                    ui.separator();
                    if ui.button("卸载应用").clicked() { uninstall_pkg = Some(a.package.clone()); ui.close_menu(); }
                });
            }
        });
        if let Some(p) = launch_pkg { self.app_control(&p, "launch"); }
        if let Some(p) = export_pkg { self.export_apk(&p); }
        if let Some(p) = uninstall_pkg {
            self.confirm_dialog = Some(ConfirmDialog {
                title: format!("确认卸载应用 {} 吗？", p),
                body: "卸载后该应用在手机上的数据将被清除。".into(),
                confirm_label: "卸载".into(),
                action: ConfirmAction::UninstallApp(p),
            });
        }
    }

    fn app_control(&mut self, pkg: &str, op: &str) {
        let Some(serial) = self.selected_serial.clone() else { return };
        let script = match op {
            "launch" => format!("monkey -p {} -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1", sh_quote(pkg)),
            _ => format!("am force-stop {} >/dev/null 2>&1", sh_quote(pkg)),
        };
        let rt = self.rt.clone();
        std::thread::spawn(move || {
            let _ = rt.shell_raw(&serial, &script);
        });
        self.set_status(if op == "launch" { format!("已在手机上启动 {}", pkg) } else { format!("已停止 {}", pkg) });
    }

    fn export_apk(&mut self, pkg: &str) {
        let Some(serial) = self.selected_serial.clone() else { return };
        let Some(dir) = rfd::FileDialog::new().set_title("选择 APK 保存目录").pick_folder() else { return };
        let rt = self.rt.clone();
        let pkg = pkg.to_string();
        let tx = self.transfer_tx.clone();
        self.transfer_progress = Some(crate::model::TransferProgress {
            label: format!("正在导出 {}", pkg),
            done: 0,
            total: 1,
            current_pct: 0.0,
        });
        std::thread::spawn(move || {
            if let Ok(out) = rt.shell_str(&serial, &format!("pm path {}", sh_quote(&pkg))) {
                let apk_paths: Vec<String> = out.lines().filter_map(|l| l.trim().strip_prefix("package:").map(|s| s.to_string())).collect();
                let mut ok = true;
                for p in &apk_paths {
                    let fname = if p.ends_with("base.apk") || !p.contains("split_") {
                        format!("{}.apk", pkg)
                    } else {
                        format!("{}_{}", pkg, p.rsplit('/').next().unwrap_or("split.apk"))
                    };
                    if rt.pull_one(&serial, p, &dir.join(fname)).is_err() {
                        ok = false;
                    }
                }
                let _ = tx.send(crate::model::TransferProgress {
                    label: if ok { format!("APK 已导出到 {}", dir.display()) } else { format!("APK 导出部分失败") },
                    done: 1,
                    total: 1,
                    current_pct: 100.0,
                });
            }
        });
        let _ = &mut self.transfer_cancel;
    }

    pub fn render_clipboard(&mut self, ui: &mut egui::Ui) {
        let channel_active = self.mirror_state == crate::app::MirrorState::Running;

        ui.horizontal(|ui| {
            ui.label(RichText::new("剪贴板").size(18.0).strong().color(TEXT_MAIN));
            if channel_active {
                ui.label(RichText::new("● 剪贴板通道运行中（scrcpy 控制协议）").size(12.0).color(Color32::from_rgb(60, 155, 85)));
            } else {
                ui.label(RichText::new("○ 剪贴板通道未启动").size(12.0).color(TEXT_SUB));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if channel_active {
                    if small_action_button(ui, "停止剪贴板通道", true).clicked() {
                        self.stop_mirror();
                        self.toast("剪贴板通道已停止");
                    }
                } else if small_action_button(ui, "启动剪贴板后台通道（无画面）", true).clicked() {
                    self.start_mirror(false);
                }
            });
        });
        ui.add_space(6.0);
        ui.label(RichText::new("使用 scrcpy 控制通道双向同步剪贴板，不安装任何手机应用。仅在剪贴板后台通道或实时投屏运行时生效。").size(12.0).color(TEXT_SUB));
        ui.add_space(12.0);

        let w = (ui.available_width() - 20.0) / 2.0;
        ui.horizontal_top(|ui| {
            egui::Frame::default().fill(Color32::WHITE).corner_radius(8).stroke(egui::Stroke::new(1.0, BORDER)).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
                ui.set_width(w);
                ui.label(RichText::new("电脑剪贴板").size(14.0).strong().color(TEXT_MAIN));
                ui.add_space(6.0);
                ui.add(egui::TextEdit::multiline(&mut self.clipboard_text).desired_rows(9).desired_width(w - 28.0).hint_text("输入或粘贴文本..."));
                ui.add_space(8.0);
                if small_action_button(ui, "读取电脑剪贴板", true).clicked() {
                    if let Some(cb) = self.os_clipboard.as_mut() {
                        if let Ok(t) = cb.get_text() {
                            self.clipboard_text = t;
                            self.toast("已读取电脑剪贴板");
                        }
                    }
                }
                let can_send = channel_active || self.mirror_state == crate::app::MirrorState::Starting;
                if small_action_button(ui, "发送到手机剪贴板", can_send).clicked() && !self.clipboard_text.is_empty() {
                    self.last_sent_clipboard = self.clipboard_text.clone();
                    self.send_mirror_cmd(ControlCmd::SetClipboard {
                        text: self.clipboard_text.clone(),
                        paste: false,
                        sequence: HandShakerApp::now_seq(),
                    });
                    self.toast("已发送文本到手机剪贴板");
                }
                if !can_send && small_action_button(ui, "启动通道并发送", true).clicked() && !self.clipboard_text.is_empty() {
                    self.pending_clipboard = Some(self.clipboard_text.clone());
                    self.start_mirror(false);
                }
                if small_action_button(ui, "粘贴到手机光标处", channel_active).clicked() && !self.clipboard_text.is_empty() {
                    self.send_mirror_cmd(ControlCmd::SetClipboard {
                        text: self.clipboard_text.clone(),
                        paste: true,
                        sequence: HandShakerApp::now_seq(),
                    });
                    self.toast("已写入手机剪贴板并模拟粘贴");
                }
            });

            ui.add_space(12.0);

            egui::Frame::default().fill(Color32::WHITE).corner_radius(8).stroke(egui::Stroke::new(1.0, BORDER)).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
                ui.set_width(w);
                ui.label(RichText::new("手机剪贴板").size(14.0).strong().color(TEXT_MAIN));
                ui.add_space(6.0);
                ui.add(egui::TextEdit::multiline(&mut self.device_clipboard).desired_rows(9).desired_width(w - 28.0).hint_text("手机复制内容后将自动出现在这里..."));
                ui.add_space(8.0);
                if small_action_button(ui, "复制到电脑剪贴板", true).clicked() {
                    if let Some(cb) = self.os_clipboard.as_mut() {
                        let _ = cb.set_text(self.device_clipboard.clone());
                    }
                    self.toast("已复制手机剪贴板内容到电脑");
                }
                if small_action_button(ui, "请求手机剪贴板", channel_active).clicked() {
                    self.send_mirror_cmd(ControlCmd::GetClipboard);
                }
                ui.add_space(4.0);
                ui.checkbox(&mut self.mirror_clipboard_sync, RichText::new("自动同步手机剪贴板到电脑").size(12.0).color(TEXT_SUB));
                let _ = fmt_bytes(0);
            });
        });

        let _ = (self.last_sent_clipboard.clone(), crate::adb::sh_quote(""));
        let _ = MediaKind::Image;
        let _ = std::sync::atomic::AtomicU64::new(0).load(Ordering::Relaxed);
    }
}
