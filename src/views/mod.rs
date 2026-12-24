pub mod extras;
pub mod files;
pub mod home;
pub mod media;
pub mod mirror;
pub mod photos;

use eframe::egui::{self, Color32, RichText, Vec2};

pub const BG_MAIN: Color32 = Color32::from_rgb(250, 250, 250);
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(234, 234, 228);
pub const BG_TITLE: Color32 = Color32::from_rgb(247, 247, 243);
pub const BG_CARD: Color32 = Color32::WHITE;
pub const BORDER: Color32 = Color32::from_rgb(218, 218, 210);
pub const TEXT_MAIN: Color32 = Color32::from_rgb(45, 45, 48);
pub const TEXT_SUB: Color32 = Color32::from_rgb(125, 125, 120);
pub const ACCENT: Color32 = Color32::from_rgb(78, 132, 198);

pub fn segmented_tabs(ui: &mut egui::Ui, labels: &[&str], active: &mut usize, height: f32) -> bool {
    let mut changed = false;
    egui::Frame::default()
        .fill(Color32::from_rgb(239, 239, 233))
        .corner_radius(height / 2.0)
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (i, label) in labels.iter().enumerate() {
                    let is_on = *active == i;
                    let btn = egui::Button::new(
                        RichText::new(*label)
                            .size(13.0)
                            .color(if is_on { TEXT_MAIN } else { TEXT_SUB }),
                    )
                    .min_size(Vec2::new(64.0, height - 6.0))
                    .fill(if is_on { Color32::WHITE } else { Color32::TRANSPARENT })
                    .stroke(if is_on {
                        egui::Stroke::new(1.0, Color32::from_rgb(214, 214, 208))
                    } else {
                        egui::Stroke::NONE
                    })
                    .corner_radius((height / 2.0 - 3.0) as u8);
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
    let btn = egui::Button::new(RichText::new(label).size(12.5).color(if enabled { TEXT_MAIN } else { Color32::from_rgb(175, 175, 170) }))
        .fill(Color32::from_rgb(246, 246, 242))
        .stroke(egui::Stroke::new(1.0, if enabled { Color32::from_rgb(210, 210, 202) } else { Color32::from_rgb(230, 230, 225) }))
        .corner_radius(5)
        .min_size(Vec2::new(0.0, 28.0));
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
