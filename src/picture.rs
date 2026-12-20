use std::path::Path;

use eframe::egui::{self, Color32, Rect, Sense, Vec2, vec2};

use crate::{
    dxf_measure::{Geometry, MeasureMode},
    export::{Export, ExportTarget},
    gif_preview::Animation,
    ink::Ink,
};

pub struct Picture {
    texture: egui::TextureHandle,
    description: String,
    zoom: f32,
    pan: Vec2,
    export: Export,
    ink: Ink,
    drawing_allowed: bool,
    animation: Option<Animation>,
    dxf_measure: Option<MeasureMode>,
}

impl Picture {
    pub fn new(
        ctx: &egui::Context,
        image: impl Into<egui::ImageData>,
        description: String,
        drawing_allowed: bool,
    ) -> Self {
        Self {
            texture: ctx.load_texture("Picture", image, egui::TextureOptions::LINEAR),
            description,
            zoom: 1.0,
            pan: Vec2::ZERO,
            export: Export::default(),
            ink: Ink::default(),
            drawing_allowed,
            animation: None,
            dxf_measure: None,
        }
    }

    pub fn dxf(ctx: &egui::Context, image: egui::ColorImage, geometry: Option<Geometry>) -> Self {
        let label = if geometry.is_some() {
            "DXF · drawing units"
        } else {
            "DXF · model space"
        };
        let mut picture = Self::new(ctx, image, label.into(), false);
        picture.dxf_measure = geometry.map(MeasureMode::new);
        picture
    }

    pub fn animated(ctx: &egui::Context, animation: Animation) -> Self {
        let first = animation.first();
        let label = format!("{} × {} · GIF animation", first.width(), first.height());
        let mut picture = Self::new(ctx, first, label, true);
        picture.animation = Some(animation);
        picture
    }

    pub fn pause_animation(&mut self) {
        if let Some(animation) = &mut self.animation {
            animation.pause();
        }
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui) {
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
        if let Some(measure) = &mut self.dxf_measure {
            ui.separator();
            measure.toolbar(ui);
        }
        if self.drawing_allowed {
            ui.separator();
            self.ink.toolbar(ui, 0);
        }
        if let Some(animation) = &mut self.animation {
            animation.toolbar(ui, self.ink.enabled, &mut self.texture);
            if self.ink.enabled {
                ui.weak("Drawing on first frame");
            }
        }
    }

    pub fn can_export(&self) -> bool {
        self.export.available() && (!self.drawing_allowed || self.ink.has_marks())
    }

    pub fn request_export(&mut self, path: &Path) {
        let target = if self.drawing_allowed {
            ExportTarget::AnnotatedImage(self.ink.snapshot(0))
        } else {
            ExportTarget::DxfModelSpace
        };
        self.export.request(path, target);
    }

    pub fn has_marks(&self) -> bool {
        self.ink.has_marks()
    }

    fn zoom_by(&mut self, scale: f32, anchor: Vec2) {
        let next = (self.zoom * scale).clamp(0.1, 16.0);
        self.pan = anchor + (self.pan - anchor) * (next / self.zoom);
        self.zoom = next;
    }

    pub fn show(&mut self, ui: &mut egui::Ui, path: &Path) {
        self.export.show_dialog(ui, path);
        self.export.feedback(ui);
        let sense = if self.ink.enabled {
            Sense::hover()
        } else if self
            .dxf_measure
            .as_ref()
            .is_some_and(|measure| measure.enabled)
        {
            Sense::click_and_drag()
        } else {
            Sense::drag()
        };
        let (viewport, response) = ui.allocate_exact_size(ui.available_size(), sense);
        if !viewport.is_positive() {
            return;
        }
        if let Some(animation) = &mut self.animation {
            animation.show(ui, &mut self.texture);
        }
        if response.dragged() {
            self.pan += crate::viewport_drag_delta(&response);
        }
        if let Some(cursor) = ui
            .input(|input| input.pointer.hover_pos())
            .filter(|&p| viewport.contains(p))
        {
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
        self.ink
            .record(ui, 0, image_rect, viewport.intersect(ui.clip_rect()));
        self.ink.paint(&painter, 0, image_rect);
        if let Some(measure) = &mut self.dxf_measure {
            measure.show(ui, &response, image_rect, &painter);
        }
    }
}
