use std::path::Path;

use eframe::egui::{self, Color32, Rect, Sense, Vec2, vec2};

use crate::export::{Export, ExportTarget};

pub struct Picture {
    texture: egui::TextureHandle,
    description: String,
    zoom: f32,
    pan: Vec2,
    export: Export,
}

impl Picture {
    pub fn new(ctx: &egui::Context, image: egui::ColorImage, description: String) -> Self {
        Self {
            texture: ctx.load_texture("Picture", image, egui::TextureOptions::LINEAR),
            description,
            zoom: 1.0,
            pan: Vec2::ZERO,
            export: Export::default(),
        }
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui, path: &Path, is_dxf: bool) {
        if ui.button("−").on_hover_text("Zoom out").clicked() {
            self.zoom_by(0.8, Vec2::ZERO);
        }
        ui.monospace(format!("{:.0}%", self.zoom * 100.0));
        if ui.button("+").on_hover_text("Zoom in").clicked() {
            self.zoom_by(1.25, Vec2::ZERO);
        }
        if ui.button("Fit").clicked() {
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
        }
        ui.separator();
        ui.label(&self.description)
            .on_hover_text("Drag to pan · Wheel to zoom");
        if is_dxf {
            self.export
                .button(ui, path, ExportTarget::DxfModelSpace, true);
        }
    }

    pub fn can_export(&self) -> bool {
        self.export.available()
    }

    pub fn request_export(&mut self, path: &Path) {
        self.export.request(path, ExportTarget::DxfModelSpace);
    }

    fn zoom_by(&mut self, scale: f32, anchor: Vec2) {
        let next = (self.zoom * scale).clamp(0.1, 16.0);
        self.pan = anchor + (self.pan - anchor) * (next / self.zoom);
        self.zoom = next;
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.export.feedback(ui);
        let (viewport, response) = ui.allocate_exact_size(ui.available_size(), Sense::drag());
        if !viewport.is_positive() {
            return;
        }
        if response.dragged() {
            self.pan += crate::viewport_drag_delta(&response);
        }
        if let Some(cursor) = response.hover_pos() {
            let wheel = ui.input(|input| input.smooth_scroll_delta.y);
            self.zoom_by((wheel * 0.003).exp(), cursor - viewport.center());
        }
        let image_size = self.texture.size_vec2();
        let available = (viewport.size() - vec2(16.0, 16.0)).max(vec2(1.0, 1.0));
        let fit = (available.x / image_size.x).min(available.y / image_size.y);
        let image_rect =
            Rect::from_center_size(viewport.center() + self.pan, image_size * fit * self.zoom);
        let painter = ui.painter_at(viewport);
        painter.rect_filled(viewport, 4.0, ui.visuals().extreme_bg_color);
        painter.image(
            self.texture.id(),
            image_rect,
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}
