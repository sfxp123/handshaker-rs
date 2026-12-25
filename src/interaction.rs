use crate::app::HandShakerApp;
use crate::model::Category;
use crate::selection::{self, MarqueeDrag};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use std::collections::HashSet;

#[cfg(windows)]
#[derive(Clone, Copy)]
struct WinResizeDrag {
    hwnd: usize,
    left: bool,
    right: bool,
    top: bool,
    bottom: bool,
    start_x: i32,
    start_y: i32,
    orig_l: i32,
    orig_t: i32,
    orig_w: i32,
    orig_h: i32,
    min_w: i32,
    min_h: i32,
}

#[cfg(windows)]
thread_local! {
    static WIN_RESIZE: std::cell::RefCell<Option<WinResizeDrag>> = const { std::cell::RefCell::new(None) };
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MarqueeStart {
    /// Windows file-explorer behavior: drag must begin on empty background space.
    OnlyEmpty,
    /// Photo-gallery behavior: drag may begin on a tile (movement > 6px turns it into a box select).
    Anywhere,
}

impl HandShakerApp {
    pub fn handle_click_select(&mut self, ordered_paths: &[String], clicked: &str, ctrl: bool, shift: bool) {
        selection::apply_click(&mut self.selected_files, &mut self.select_anchor, ordered_paths, clicked, ctrl, shift);
    }

    /// Drive rubber-band selection from global pointer state and analytic item rectangles.
    /// Returns the vertical scroll delta to apply this frame for edge auto-scrolling
    /// (positive = scroll down toward lower items, negative = scroll up toward top items).
    pub fn update_marquee(
        &mut self,
        ctx: &egui::Context,
        view_rect: Rect,
        items: &[(String, Rect)],
        start_mode: MarqueeStart,
        exclusion_rects: &[Rect],
    ) -> f32 {
        if self.confirm_dialog.is_some() || self.input_dialog.is_some() || self.preview_photo.is_some() || self.preview_video.is_some() || self.device_switcher_open {
            self.marquee = None;
            return 0.0;
        }
        let (pressed, down, raw_pos, ctrl) = ctx.input(|i| {
            (
                i.pointer.button_pressed(egui::PointerButton::Primary),
                i.pointer.button_down(egui::PointerButton::Primary),
                i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()),
                i.modifiers.ctrl,
            )
        });

        if pressed && self.marquee.is_none() {
            if let Some(p) = raw_pos {
                if view_rect.contains(p) && !exclusion_rects.iter().any(|r| r.contains(p)) {
                    let over_item = items.iter().any(|(_, r)| r.contains(p));
                    let allowed = match start_mode {
                        MarqueeStart::OnlyEmpty => !over_item,
                        MarqueeStart::Anywhere => true,
                    };
                    if allowed {
                        self.marquee = Some(MarqueeDrag {
                            start: p,
                            cur: p,
                            base: if ctrl { self.selected_files.clone() } else { HashSet::new() },
                            additive: ctrl,
                            from_empty: !over_item,
                            moved: false,
                        });
                    }
                }
            }
        }

        if down {
            if let Some(m) = self.marquee.as_mut() {
                if let Some(p) = raw_pos {
                    let cur = Pos2::new(
                        p.x.clamp(view_rect.left(), view_rect.right()),
                        p.y.clamp(view_rect.top(), view_rect.bottom()),
                    );
                    m.cur = cur;
                    if !m.moved && selection::marquee_moved(m.start, cur) {
                        m.moved = true;
                    }
                }
                if m.moved {
                    let band = Rect::from_two_pos(m.start, m.cur);
                    self.selected_files = selection::apply_marquee(&m.base, items, band, m.additive);
                    if let Some(last_hit) = items.iter().filter(|(_, r)| r.intersects(band)).last() {
                        self.select_anchor = Some(last_hit.0.clone());
                    }
                }
            }
        } else if let Some(m) = self.marquee.take() {
            // Plain click on empty background clears the selection, like Explorer.
            if m.from_empty && !m.moved && !m.additive {
                self.selected_files.clear();
                self.select_anchor = None;
            }
        }

        if let Some(m) = self.marquee.as_ref().filter(|m| m.moved) {
            let band = Rect::from_two_pos(m.start, m.cur).intersect(view_rect);
            if band.width() > 0.5 && band.height() > 0.5 {
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("hs_marquee_band")));
                painter.rect_filled(band, 2.0, Color32::from_rgba_unmultiplied(244, 174, 46, 42));
                painter.rect_stroke(band, 2.0, Stroke::new(1.2, Color32::from_rgb(230, 152, 20)), egui::StrokeKind::Inside);
            }
        }

        let auto_scroll = self.marquee_edge_scroll(ctx, view_rect);
        if auto_scroll != 0.0 {
            ctx.request_repaint();
        }
        auto_scroll
    }

    /// Edge auto-scroll delta while dragging a marquee (positive = down, negative = up).
    pub fn marquee_edge_scroll(&self, ctx: &egui::Context, view_rect: Rect) -> f32 {
        if !self.marquee.as_ref().map(|m| m.moved).unwrap_or(false) {
            return 0.0;
        }
        let pointer = ctx.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()));
        if let Some(p) = pointer {
            let edge = 38.0_f32;
            if p.y > view_rect.bottom() - edge {
                return ((p.y - (view_rect.bottom() - edge)) / edge * 44.0).clamp(5.0, 34.0);
            } else if p.y < view_rect.top() + edge {
                return -(((view_rect.top() + edge) - p.y) / edge * 44.0).clamp(5.0, 34.0);
            }
        }
        0.0
    }

    pub fn apply_select_all(&mut self, pool: &[crate::model::RemoteFile]) {
        self.selected_files = pool.iter().map(|f| f.path.clone()).collect();
        self.select_anchor = pool.last().map(|f| f.path.clone());
    }

    pub fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        // 1) Whole-interface zoom (Ctrl+wheel, Ctrl +/-, Ctrl+0).
        // egui routes Ctrl+wheel out of smooth_scroll_delta, but raw_scroll_delta keeps the raw delta.
        let ctrl = ctx.input(|i| i.modifiers.ctrl);
        let raw_wheel_y = ctx.input(|i| i.raw_scroll_delta.y);
        let mut zoom = self.ui_zoom;
        if ctrl && raw_wheel_y.abs() > 0.5 {
            zoom += if raw_wheel_y > 0.0 { 0.1 } else { -0.1 };
        }
        if ctx.input(|i| i.modifiers.ctrl && (i.key_pressed(egui::Key::Equals) || i.key_pressed(egui::Key::Plus))) {
            zoom += 0.1;
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Minus)) {
            zoom -= 0.1;
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Num0)) {
            zoom = 1.0;
        }
        let clamped = ((zoom.clamp(0.8, 1.6)) * 100.0).round() / 100.0;
        if (clamped - self.ui_zoom).abs() > 0.001 {
            self.ui_zoom = clamped;
            ctx.set_zoom_factor(clamped);
            self.status_message = format!("界面缩放 {}%（Ctrl+滚轮 / Ctrl+0 复位）", (clamped * 100.0).round() as i32);
            self.status_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
        }

        if self.confirm_dialog.is_some() || self.input_dialog.is_some() {
            return;
        }

        if self.preview_video.is_some() {
            return; // video preview modal handles its own keys
        }

        // Preview modal: Esc/arrows handled by preview UI; Del deletes the currently viewed photo.
        if self.preview_photo.is_some() {
            if !ctx.wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
                let cur_path = self.preview_photo.as_ref().map(|p| p.path.clone()).unwrap_or_default();
                if let Some(f) = self.photos.iter().find(|f| f.path == cur_path).cloned() {
                    self.request_delete_files(vec![f]);
                }
            }
            return;
        }

        if ctx.wants_keyboard_input() {
            return;
        }

        let category_selectable = matches!(
            self.category,
            Category::File | Category::Download | Category::Photo | Category::Music | Category::Video
        );

        let ctrl_a_pressed = ctx.input(|i| {
            i.events.iter().any(|ev| matches!(
                ev,
                egui::Event::Key { key: egui::Key::A, pressed: true, modifiers, .. } if modifiers.ctrl
            ))
        });
        if category_selectable && ctrl_a_pressed {
            self.select_all_requested = true;
        }

        if matches!(self.category, Category::File | Category::Download) {
            // egui-winit converts Ctrl+C/X/V into dedicated Copy/Cut/Paste events before Key events.
            let (cc, cx, cv) = ctx.input(|i| {
                let mut cc = false;
                let mut cx = false;
                let mut cv = false;
                for ev in &i.events {
                    match ev {
                        egui::Event::Copy => cc = true,
                        egui::Event::Cut => cx = true,
                        egui::Event::Paste(_) => cv = true,
                        egui::Event::Key { key: egui::Key::C, pressed: true, modifiers, .. } if modifiers.ctrl => cc = true,
                        egui::Event::Key { key: egui::Key::X, pressed: true, modifiers, .. } if modifiers.ctrl => cx = true,
                        egui::Event::Key { key: egui::Key::V, pressed: true, modifiers, .. } if modifiers.ctrl => cv = true,
                        _ => {}
                    }
                }
                (cc, cx, cv)
            });
            if cc || cx {
                let files: Vec<crate::model::RemoteFile> = self.file_entries.iter().filter(|f| self.selected_files.contains(&f.path)).cloned().collect();
                self.copy_cut_files(files, cx);
                return;
            }
            if cv {
                let dir = self.file_path.clone();
                self.paste_clipboard_into(&dir);
                return;
            }
        }

        if category_selectable && !self.selected_files.is_empty() && ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
            let mut seen = HashSet::new();
            let mut files = Vec::new();
            for f in self
                .file_entries
                .iter()
                .chain(self.photos.iter())
                .chain(self.videos.iter())
                .chain(self.music.iter())
            {
                if self.selected_files.contains(&f.path) && seen.insert(f.path.clone()) {
                    files.push(f.clone());
                }
            }
            if !files.is_empty() {
                self.request_delete_files(files);
            }
        }

        if !self.selected_files.is_empty() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.selected_files.clear();
            self.select_anchor = None;
        }
    }

    /// Border/corner resize on our undecorated window using physical Win32 cursor & window rects
    /// (avoids winit's buggy WM_NCLBUTTONDOWN lparam in `drag_resize_window`).
    pub fn handle_window_resize(&mut self, ctx: &egui::Context) {
        let (maximized, fullscreen) = ctx.input(|i| {
            (i.viewport().maximized.unwrap_or(false), i.viewport().fullscreen.unwrap_or(false))
        });
        if maximized || fullscreen {
            return;
        }
        let inner = ctx.screen_rect();

        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("win_resize_grip")));
        let br = inner.right_bottom();
        for offset in [6.0_f32, 11.0, 16.0] {
            painter.line_segment(
                [Pos2::new(br.x - offset, br.y - 1.0), Pos2::new(br.x - 1.0, br.y - offset)],
                Stroke::new(1.0, Color32::from_rgb(196, 202, 212)),
            );
        }

        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                FindWindowW, GetCursorPos, GetWindowRect, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
            };

            let (pos, pressed, down) = ctx.input(|i| {
                (
                    i.pointer.hover_pos(),
                    i.pointer.button_pressed(egui::PointerButton::Primary),
                    i.pointer.button_down(egui::PointerButton::Primary),
                )
            });

            if pressed {
                if let Some(p) = pos {
                    if inner.expand(4.0).contains(p) {
                        let thick = 6.0;
                        let left = p.x <= inner.left() + thick;
                        let right = p.x >= inner.right() - thick && p.y >= inner.top() + 46.0;
                        let bottom = p.y >= inner.bottom() - thick;
                        let top_allowed = p.x < inner.left() + 7.0
                            || (p.x > inner.left() + 150.0 && p.x < inner.right() - 210.0);
                        let top = p.y <= inner.top() + thick && top_allowed;

                        if left || right || top || bottom {
                            let title_w: Vec<u16> = "HandShaker File Manager - Rust\0".encode_utf16().collect();
                            unsafe {
                                let hwnd = FindWindowW(std::ptr::null(), title_w.as_ptr());
                                if !hwnd.is_null() {
                                    let mut r = std::mem::zeroed();
                                    let mut pt = std::mem::zeroed();
                                    if GetWindowRect(hwnd, &mut r) != 0 && GetCursorPos(&mut pt) != 0 {
                                        let scale = (r.right - r.left) as f32 / inner.width().max(1.0);
                                        let min_w = (980.0 * scale) as i32;
                                        let min_h = (660.0 * scale) as i32;
                                        WIN_RESIZE.with(|d| {
                                            *d.borrow_mut() = Some(WinResizeDrag {
                                                hwnd: hwnd as usize,
                                                left, right, top, bottom,
                                                start_x: pt.x, start_y: pt.y,
                                                orig_l: r.left, orig_t: r.top,
                                                orig_w: r.right - r.left,
                                                orig_h: r.bottom - r.top,
                                                min_w, min_h,
                                            });
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let mut apply_rect: Option<(usize, i32, i32, i32, i32)> = None;
            if !down {
                WIN_RESIZE.with(|d| *d.borrow_mut() = None);
            } else {
                let snap = WIN_RESIZE.with(|d| d.borrow().as_ref().copied());
                if let Some(s) = snap {
                    let mut pt = unsafe { std::mem::zeroed() };
                    if unsafe { GetCursorPos(&mut pt) } != 0 {
                        let dx = pt.x - s.start_x;
                        let dy = pt.y - s.start_y;
                        let mut l = s.orig_l;
                        let mut t = s.orig_t;
                        let mut r = s.orig_l + s.orig_w;
                        let mut b = s.orig_t + s.orig_h;
                        if s.left {
                            l = (s.orig_l + dx).min(r - s.min_w);
                        }
                        if s.right {
                            r = (s.orig_l + s.orig_w + dx).max(l + s.min_w);
                        }
                        if s.top {
                            t = (s.orig_t + dy).min(b - s.min_h);
                        }
                        if s.bottom {
                            b = (s.orig_t + s.orig_h + dy).max(t + s.min_h);
                        }
                        apply_rect = Some((s.hwnd, l, t, r - l, b - t));
                    }
                }
            }
            if let Some((h, l, t, w, hh)) = apply_rect {
                unsafe {
                    let hwnd: windows_sys::Win32::Foundation::HWND = h as *mut _;
                    SetWindowPos(hwnd, std::ptr::null_mut(), l, t, w, hh, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                ctx.request_repaint();
            }
        }

        // Hover resize cursors on edges (computed in viewport-local points).
        if let Some(p) = ctx.input(|i| i.pointer.hover_pos()) {
            if inner.expand(4.0).contains(p) {
                let thick = 6.0;
                let left = p.x <= inner.left() + thick;
                let right = p.x >= inner.right() - thick && p.y >= inner.top() + 46.0;
                let bottom = p.y >= inner.bottom() - thick;
                let top_allowed = p.x < inner.left() + 7.0
                    || (p.x > inner.left() + 150.0 && p.x < inner.right() - 210.0);
                let top = p.y <= inner.top() + thick && top_allowed;
                let cursor = match (left, right, top, bottom) {
                    (true, _, true, _) | (_, true, _, true) => Some(egui::CursorIcon::ResizeNwSe),
                    (true, _, _, true) | (_, true, true, _) => Some(egui::CursorIcon::ResizeNeSw),
                    (true, _, _, _) | (_, true, _, _) => Some(egui::CursorIcon::ResizeHorizontal),
                    (_, _, true, _) | (_, _, _, true) => Some(egui::CursorIcon::ResizeVertical),
                    _ => None,
                };
                if let Some(c) = cursor {
                    ctx.set_cursor_icon(c);
                }
            }
        }
    }
}
