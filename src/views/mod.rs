pub mod extras;
pub mod files;
pub mod home;
pub mod media;
pub mod mirror;
pub mod photos;

use eframe::egui::{self, Color32, RichText, Vec2};

pub const BG_MAIN: Color32 = Color32::from_rgb(247, 248, 250);
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(241, 242, 245);
pub const BG_TITLE: Color32 = Color32::from_rgb(250, 250, 252);
pub const BG_CARD: Color32 = Color32::WHITE;
pub const BORDER: Color32 = Color32::from_rgb(229, 232, 238);
pub const TEXT_MAIN: Color32 = Color32::from_rgb(34, 37, 44);
pub const TEXT_SUB: Color32 = Color32::from_rgb(122, 128, 140);
pub const ACCENT: Color32 = Color32::from_rgb(244, 174, 46);
pub const ACCENT_TEXT: Color32 = Color32::from_rgb(190, 118, 14);
pub const ACCENT_BG: Color32 = Color32::from_rgb(255, 245, 224);

pub fn segmented_tabs(ui: &mut egui::Ui, labels: &[&str], active: &mut usize, height: f32) -> bool {
    let mut changed = false;
    egui::Frame::default()
        .fill(Color32::from_rgb(235, 237, 242))
        .corner_radius(height / 2.0)
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (i, label) in labels.iter().enumerate() {
                    let is_on = *active == i;
                    let font = if is_on {
                        RichText::new(*label).size(12.5).strong().color(Color32::from_rgb(74, 50, 8))
                    } else {
                        RichText::new(*label).size(12.5).color(Color32::from_rgb(102, 108, 120))
                    };
                    let r = (height / 2.0).max(4.0) as u8;
                    let btn = egui::Button::new(font)
                        .min_size(Vec2::new(60.0, height - 6.0))
                        .fill(if is_on { Color32::WHITE } else { Color32::TRANSPARENT })
                        .stroke(if is_on {
                            egui::Stroke::new(1.0, Color32::from_rgb(225, 218, 198))
                        } else {
                            egui::Stroke::NONE
                        })
                        .corner_radius(r.saturating_sub(3).max(1));
                    if ui.add(btn).clicked() && !is_on {
                        *active = i;
                        changed = true;
                    }
                }
            });
        });
    changed
}

pub fn small_action_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).size(12.0).color(if enabled { TEXT_MAIN } else { Color32::from_rgb(175, 180, 190) }))
        .corner_radius(7)
        .min_size(Vec2::new(0.0, 30.0));
    ui.add_enabled(enabled, btn)
}

pub fn draw_placeholder_icon(ui: &egui::Ui, rect: egui::Rect, kind: &str) {
    let p = ui.painter();
    match kind {
        "folder" => {
            let body = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 6.0, rect.top() + 14.0),
                egui::pos2(rect.right() - 6.0, rect.bottom() - 8.0),
            );
            p.rect_filled(body, 4, Color32::from_rgb(244, 192, 68));
            p.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(rect.left() + 6.0, rect.top() + 8.0),
                    egui::pos2(rect.left() + 34.0, rect.top() + 20.0),
                ),
                3,
                Color32::from_rgb(236, 176, 46),
            );
        }
        _ => {
            p.rect_filled(rect.shrink(4.0), 8, Color32::from_rgb(232, 236, 242));
        }
    }
}
