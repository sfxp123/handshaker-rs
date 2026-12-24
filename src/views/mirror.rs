use crate::app::{HandShakerApp, MirrorState};
use crate::mirror::*;
use crate::views::{small_action_button, TEXT_MAIN, TEXT_SUB};
use eframe::egui::{self, Color32, Key, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::time::{Duration, Instant};

fn map_egui_key(k: Key) -> Option<i32> {
    match k {
        Key::Backspace => Some(KEY_DEL),
        Key::Delete => Some(KEY_FORWARD_DEL),
        Key::Enter => Some(KEY_ENTER),
        Key::Tab => Some(KEY_TAB),
        Key::ArrowUp => Some(KEY_DPAD_UP),
        Key::ArrowDown => Some(KEY_DPAD_DOWN),
        Key::ArrowLeft => Some(KEY_DPAD_LEFT),
        Key::ArrowRight => Some(KEY_DPAD_RIGHT),
        Key::Home => Some(KEY_HOME),
        Key::End => Some(123),
        Key::PageUp => Some(92),
        Key::PageDown => Some(93),
        _ => None,
    }
}

impl HandShakerApp {
    pub fn render_mirror(&mut self, ui: &mut egui::Ui) {
        let session_active = self.mirror.is_some() && self.mirror_state != MirrorState::Stopped;

        ui.horizontal(|ui| {
            ui.label(RichText::new("实时投屏与操控").size(18.0).strong().color(TEXT_MAIN));
            ui.label(RichText::new("scrcpy 协议 · OpenH264 解码 · 手机端零安装").size(12.0).color(TEXT_SUB));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if session_active {
                    if small_action_button(ui, "停止会话", true).clicked() {
                        self.stop_mirror();
                    }
                    ui.checkbox(&mut self.mirror_show_log, RichText::new("日志").size(12.0));
                }
            });
        });
        ui.add_space(8.0);

        if !session_active || !self.mirror_has_video {
            self.render_mirror_launcher(ui, session_active);
            return;
        }

        // Active video mirror layout
        let avail = ui.available_rect_before_wrap();
        let ctrl_w = 224.0;
        let canvas_w = (avail.width() - ctrl_w - 12.0).max(200.0);
        let canvas_h = avail.height().max(300.0);

        let mut pos_down: Option<Pos2> = None;
        let mut pos_move: Option<Pos2> = None;
        let mut pos_up: Option<Pos2> = None;
        let mut scroll_at: Option<(Pos2, f32)> = None;
        let mut right_click = false;

        ui.horizontal_top(|ui| {
            // Video canvas on dark card
            let (canvas_rect, _) = ui.allocate_exact_size(Vec2::new(canvas_w, canvas_h), Sense::hover());
            ui.painter().rect_filled(canvas_rect, 8, Color32::from_rgb(30, 31, 34));

            if let Some(tex) = &self.mirror_tex {
                let sz = tex.size_vec2();
                let (fw, fh) = if self.mirror_stream_size.0 > 0 && self.mirror_stream_size.1 > 0 {
                    (self.mirror_stream_size.0 as f32, self.mirror_stream_size.1 as f32)
                } else {
                    (sz.x, sz.y)
                };
                // Use texture aspect ratio for rendering; stream size for touch coordinate frame.
                let scale = ((canvas_w - 24.0) / sz.x).min((canvas_h - 42.0) / sz.y);
                let dst_size = sz * scale;
                let dst = Rect::from_center_size(canvas_rect.center() - Vec2::new(0.0, 8.0), dst_size);
                ui.painter().image(tex.id(), dst, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);

                let resp = ui.interact(dst, egui::Id::new("mirror_touch_area"), Sense::click_and_drag());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }

                let map_pt = |p: Pos2| -> (i32, i32) {
                    let rx = ((p.x - dst.left()) / dst.width()).clamp(0.0, 1.0);
                    let ry = ((p.y - dst.top()) / dst.height()).clamp(0.0, 1.0);
                    let tx = (rx * (self.mirror_stream_size.0.max(1) as f32)) as i32;
                    let ty = (ry * (self.mirror_stream_size.1.max(1) as f32)) as i32;
                    (tx, ty)
                };

                let _ = (fw, fh);
                if resp.drag_started_by(egui::PointerButton::Primary) {
                    if let Some(p) = ui.ctx().pointer_interact_pos().or_else(|| resp.interact_pointer_pos()) {
                        pos_down = Some(Pos2::new(map_pt(p).0 as f32, map_pt(p).1 as f32));
                        self.mouse_dragging_mirror = true;
                    }
                }
                if self.mouse_dragging_mirror && ui.ctx().input(|i| i.pointer.primary_down()) {
                    if let Some(p) = ui.ctx().pointer_interact_pos() {
                        pos_move = Some(Pos2::new(map_pt(p).0 as f32, map_pt(p).1 as f32));
                    }
                }
                if self.mouse_dragging_mirror && ui.ctx().input(|i| i.pointer.button_released(egui::PointerButton::Primary)) {
                    let p = ui.ctx().pointer_interact_pos().unwrap_or_else(|| Pos2::new(dst.center().x, dst.center().y));
                    pos_up = Some(Pos2::new(map_pt(p).0 as f32, map_pt(p).1 as f32));
                    self.mouse_dragging_mirror = false;
                }
                if resp.secondary_clicked() {
                    right_click = true;
                }
                if resp.hovered() {
                    let raw = ui.ctx().input(|i| i.raw_scroll_delta);
                    if raw.y.abs() > 0.1 || raw.x.abs() > 0.1 {
                        let hp = ui.ctx().pointer_hover_pos().unwrap_or(dst.center());
                        let (tx, ty) = map_pt(hp);
                        scroll_at = Some((Pos2::new(tx as f32, ty as f32), (raw.y / 60.0).clamp(-4.0, 4.0)));
                    }
                }
            } else {
                ui.painter().text(
                    canvas_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    if self.mirror_state == MirrorState::Starting {
                        "正在连接 scrcpy 服务并启动编码器...\n（首次推送 jar 与编码器预热约需 1~2 秒）"
                    } else {
                        "等待画面数据..."
                    },
                    egui::FontId::proportional(14.0),
                    Color32::from_rgb(200, 204, 210),
                );
            }

            // HUD overlay
            let hud = format!(
                "{:.0} FPS  ·  解码 {:.1} ms  ·  {}×{}",
                self.mirror_fps, self.mirror_decode_ms, self.mirror_frame_size.0, self.mirror_frame_size.1
            );
            let hud_rect = Rect::from_min_size(canvas_rect.left_top() + Vec2::new(10.0, 10.0), Vec2::new(268.0, 24.0));
            ui.painter().rect_filled(hud_rect, 4, Color32::from_rgba_unmultiplied(0, 0, 0, 135));
            ui.painter().text(hud_rect.left_center() + Vec2::new(8.0, 0.0), egui::Align2::LEFT_CENTER, hud, egui::FontId::proportional(11.0), Color32::WHITE);

            ui.add_space(12.0);

            // Control sidebar card
            let (cr, _) = ui.allocate_exact_size(Vec2::new(ctrl_w, canvas_h), Sense::hover());
            ui.painter().rect_filled(cr, 8, Color32::WHITE);
            ui.painter().rect_stroke(cr, 8, Stroke::new(1.0, Color32::from_rgb(228, 228, 222)), egui::StrokeKind::Inside);
            let mut ctrl_ui = ui.new_child(egui::UiBuilder::new().max_rect(cr.shrink(10.0)).layout(egui::Layout::top_down(egui::Align::Min)));
            self.mirror_control_panel(&mut ctrl_ui);
        });

        // Send queued touch events
        let (sw, sh) = self.mirror_stream_size;
        if let Some(p) = pos_down {
            self.send_mirror_cmd(ControlCmd::Touch { action: ACTION_DOWN, x: p.x as i32, y: p.y as i32, w: sw, h: sh });
        }
        if let Some(p) = pos_move {
            self.send_mirror_cmd(ControlCmd::Touch { action: ACTION_MOVE, x: p.x as i32, y: p.y as i32, w: sw, h: sh });
        }
        if let Some(p) = pos_up {
            self.send_mirror_cmd(ControlCmd::Touch { action: ACTION_UP, x: p.x as i32, y: p.y as i32, w: sw, h: sh });
        }
        if let Some((p, v)) = scroll_at {
            self.send_mirror_cmd(ControlCmd::Scroll { x: p.x as i32, y: p.y as i32, w: sw, h: sh, vscroll: v });
        }
        if right_click {
            self.send_mirror_cmd(ControlCmd::BackOrScreenOn { action: ACTION_DOWN });
            self.send_mirror_cmd(ControlCmd::BackOrScreenOn { action: ACTION_UP });
        }

        // Keyboard forwarding when no UI text input has focus and mirror view is active
        if !ui.ctx().wants_keyboard_input() {
            let events = ui.ctx().input(|i| i.events.clone());
            for ev in events {
                match ev {
                    egui::Event::Key { key, pressed, .. } => {
                        if key == Key::Escape && pressed {
                            self.send_mirror_cmd(ControlCmd::BackOrScreenOn { action: ACTION_DOWN });
                            self.send_mirror_cmd(ControlCmd::BackOrScreenOn { action: ACTION_UP });
                        } else if let Some(code) = map_egui_key(key) {
                            self.send_mirror_cmd(ControlCmd::Key { action: if pressed { ACTION_DOWN } else { ACTION_UP }, keycode: code });
                        }
                    }
                    egui::Event::Text(t) if pressed_non_empty(&t) => {
                        self.send_mirror_cmd(ControlCmd::Text(t));
                    }
                    _ => {}
                }
            }
        }

        if self.mirror_show_log && !self.mirror_logs.is_empty() {
            let log_text: Vec<String> = self.mirror_logs.iter().rev().take(12).cloned().collect();
            egui::Window::new("scrcpy 服务端日志")
                .collapsible(true)
                .default_size(Vec2::new(560.0, 200.0))
                .show(ui.ctx(), |ui| {
                    for l in log_text.iter().rev() {
                        ui.label(RichText::new(l).monospace().size(10.5));
                    }
                });
        }
    }

    fn mirror_control_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("● 已连接").size(12.0).color(Color32::from_rgb(55, 160, 85)));
            ui.label(RichText::new(&self.mirror_device_name).size(11.5).color(TEXT_SUB));
        });
        ui.add_space(4.0);
        if ui.add(egui::Button::new(RichText::new("停止投屏").color(Color32::WHITE)).fill(Color32::from_rgb(214, 84, 74)).min_size(Vec2::new(ui.available_width(), 32.0))).clicked() {
            self.stop_mirror();
            return;
        }
        ui.add_space(6.0);

        ui.label(RichText::new("按键与导航").size(12.0).strong().color(TEXT_MAIN));
        ui.columns(2, |cols| {
            if cols[0].button("返回").clicked() {
                self.send_mirror_cmd(ControlCmd::BackOrScreenOn { action: ACTION_DOWN });
                self.send_mirror_cmd(ControlCmd::BackOrScreenOn { action: ACTION_UP });
            }
            if cols[1].button("主页").clicked() { self.press_key(KEY_HOME); }
            if cols[0].button("多任务").clicked() { self.press_key(KEY_RECENTS); }
            if cols[1].button("菜单").clicked() { self.press_key(KEY_MENU); }
            if cols[0].button("音量 +").clicked() { self.press_key(KEY_VOLUME_UP); }
            if cols[1].button("音量 -").clicked() { self.press_key(KEY_VOLUME_DOWN); }
            if cols[0].button("通知栏").clicked() { self.send_mirror_cmd(ControlCmd::Panel(5)); }
            if cols[1].button("旋转").clicked() { self.send_mirror_cmd(ControlCmd::Panel(11)); }
        });

        ui.add_space(8.0);
        ui.label(RichText::new("屏幕电源（适合碎屏设备）").size(12.0).strong().color(TEXT_MAIN));
        ui.columns(2, |cols| {
            if cols[0].button("点亮屏幕").clicked() { self.send_mirror_cmd(ControlCmd::DisplayPower(true)); }
            if cols[1].button("熄灭屏幕").clicked() { self.send_mirror_cmd(ControlCmd::DisplayPower(false)); }
            if cols[0].button("电源键").clicked() { self.press_key(KEY_POWER); }
            if cols[1].button("锁屏界面返回").clicked() {
                self.send_mirror_cmd(ControlCmd::BackOrScreenOn { action: ACTION_DOWN });
                self.send_mirror_cmd(ControlCmd::BackOrScreenOn { action: ACTION_UP });
            }
        });

        ui.add_space(8.0);
        ui.label(RichText::new("发送文字到手机").size(12.0).strong().color(TEXT_MAIN));
        ui.add(egui::TextEdit::singleline(&mut self.phone_text_input).desired_width(ui.available_width()).hint_text("中文/英文文本..."));
        ui.horizontal(|ui| {
            if small_action_button(ui, "输入", true).clicked() && !self.phone_text_input.trim().is_empty() {
                self.send_mirror_cmd(ControlCmd::Text(self.phone_text_input.trim().to_string()));
                self.phone_text_input.clear();
            }
            if small_action_button(ui, "剪贴板粘贴", true).clicked() && !self.phone_text_input.is_empty() {
                self.send_mirror_cmd(ControlCmd::SetClipboard { text: self.phone_text_input.clone(), paste: true, sequence: HandShakerApp::now_seq() });
            }
        });

        ui.add_space(6.0);
        if ui.button("保存当前画面截图").clicked() {
            self.save_screenshot = true;
        }

        ui.add_space(8.0);
        ui.label(RichText::new("鼠标：左键点按/拖动，滚轮滚动\n右键 = 返回；Esc = 返回/亮屏\n画面无文本框聚焦时直接转发键盘").size(10.5).color(TEXT_SUB));
    }

    fn render_mirror_launcher(&mut self, ui: &mut egui::Ui, session_active: bool) {
        let rect = ui.available_rect_before_wrap();
        let card_w = 660.0_f32.min(rect.width() - 20.0);
        let card_h = 500.0_f32.min(rect.height() - 20.0);
        let card = Rect::from_center_size(rect.center(), Vec2::new(card_w, card_h));

        let mut start_video = false;
        let mut start_clip = false;
        let mut stop_clip = false;

        egui::Area::new(egui::Id::new("mirror_launcher_card")).fixed_pos(card.min).show(ui.ctx(), |ui| {
            egui::Frame::default().fill(Color32::WHITE).corner_radius(10).stroke(Stroke::new(1.0, Color32::from_rgb(226, 226, 220))).inner_margin(egui::Margin::symmetric(24, 20)).show(ui, |ui| {
                ui.set_width(card_w - 48.0);
                self.icons.paint(ui, "big_mirror", Rect::from_min_size(ui.cursor().min, Vec2::new(58.0, 58.0)));
                ui.add_space(68.0);
                ui.label(RichText::new("scrcpy 实时屏幕镜像").size(18.0).strong().color(TEXT_MAIN));
                ui.label(RichText::new("使用官方 scrcpy-server 5.2 临时运行编码器，客户端协议、OpenH264 解码与控制消息全部用 Rust 实现。").size(12.0).color(TEXT_SUB));
                ui.add_space(10.0);

                if session_active {
                    ui.label(RichText::new("剪贴板后台通道正在运行（无画面）。切换到实时画面将重启通道。").size(12.0).color(Color32::from_rgb(180, 120, 40)));
                    if ui.button("停止剪贴板后台通道").clicked() {
                        stop_clip = true;
                    }
                    ui.add_space(6.0);
                }

                ui.horizontal(|ui| {
                    ui.label("画质档位:");
                    for (i, lbl) in ["流畅 720p/30fps", "均衡 1080p/60fps", "高清 1920p/60fps"].iter().enumerate() {
                        ui.radio_value(&mut self.mirror_preset, i, *lbl);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("视频码率:");
                    ui.add(egui::Slider::new(&mut self.mirror_bitrate_mbps, 2.0..=32.0).suffix(" Mbps"));
                });
                ui.checkbox(&mut self.mirror_audio, "同步手机声音（raw PCM 48kHz 双声道）");
                ui.checkbox(&mut self.mirror_stay_awake, "投屏期间保持唤醒");
                ui.checkbox(&mut self.mirror_clipboard_sync, "剪贴板自动同步（手机 → 电脑）");

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("▶ 开始实时投屏").size(14.0).color(Color32::WHITE)).fill(Color32::from_rgb(78, 132, 198)).min_size(Vec2::new(170.0, 38.0))).clicked() {
                        start_video = true;
                    }
                    if ui.add(egui::Button::new(RichText::new("仅启动剪贴板通道").size(12.5)).min_size(Vec2::new(150.0, 38.0))).clicked() {
                        start_clip = true;
                    }
                });

                if !self.mirror_notice.is_empty() {
                    ui.add_space(10.0);
                    ui.label(RichText::new(format!("上次投屏结束提示：{}", self.mirror_notice)).size(11.5).color(Color32::from_rgb(200, 110, 40)));
                }
            });
        });

        if start_video || start_clip {
            self.start_mirror(start_video);
        }
        if stop_clip {
            self.stop_mirror();
        }
    }
}

fn pressed_non_empty(t: &str) -> bool {
    !t.is_empty() && !t.chars().all(|c| c.is_control())
}

#[allow(dead_code)]
fn _keep_instant(_: Instant, _: Duration) {}
