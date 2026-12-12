use eframe::egui::{self, Color32, Pos2, Rect, Sense, Shape, Vec2};
use resvg::tiny_skia as skia;

use crate::loaders::LoadResult;

const MAX_STROKES: usize = 512;
const MAX_POINTS: usize = 2048;

#[derive(Clone)]
pub struct Stroke {
    points: Vec<Pos2>,
    color: Color32,
    width: f32,
}

pub struct Ink {
    pub enabled: bool,
    color: Color32,
    width: f32,
    strokes: Vec<(usize, Stroke)>,
    active: Option<usize>,
}

impl Default for Ink {
    fn default() -> Self {
        Self {
            enabled: false,
            color: Color32::from_rgb(207, 32, 54),
            width: 0.005,
            strokes: Vec::new(),
            active: None,
        }
    }
}

impl Ink {
    pub fn toolbar(&mut self, ui: &mut egui::Ui, page: usize) {
        if ui.toggle_value(&mut self.enabled, "Draw").changed() {
            self.active = None;
        }
        if self.enabled {
            ui.color_edit_button_srgba(&mut self.color)
                .on_hover_text("Ink color");
            ui.scope(|ui| {
                ui.spacing_mut().slider_width = 60.0;
                let width = ui.label("Width");
                ui.add(egui::Slider::new(&mut self.width, 0.002..=0.024).show_value(false))
                    .labelled_by(width.id);
            });
        }
        let last = self.strokes.iter().rposition(|(on, _)| *on == page);
        if ui
            .add_enabled(last.is_some(), egui::Button::new("Undo stroke"))
            .clicked()
            && let Some(last) = last
        {
            self.strokes.remove(last);
            self.active = None;
        }
        if self.strokes.len() == MAX_STROKES {
            ui.weak("Drawing limit reached");
        }
    }

    pub fn has_marks(&self) -> bool {
        !self.strokes.is_empty()
    }

    pub fn snapshot(&self, page: usize) -> Vec<Stroke> {
        self.strokes
            .iter()
            .filter(|(on, _)| *on == page)
            .map(|(_, stroke)| stroke.clone())
            .collect()
    }

    pub fn record(&mut self, ui: &egui::Ui, page: usize, rect: Rect, clip: Rect) {
        if !self.enabled || !rect.is_positive() {
            return;
        }
        let visible = rect.intersect(clip);
        if !visible.is_positive() {
            return;
        }
        let hit = ui.interact(
            visible,
            ui.id().with(("ink", page)),
            Sense::click_and_drag(),
        );
        let started = hit.drag_started_by(egui::PointerButton::Primary)
            || hit.clicked_by(egui::PointerButton::Primary);
        if started
            && self.strokes.len() < MAX_STROKES
            && let Some(origin) = ui
                .input(|input| input.pointer.press_origin())
                .or_else(|| hit.interact_pointer_pos())
        {
            self.strokes.push((
                page,
                Stroke {
                    points: vec![percent(rect, origin)],
                    color: self.color,
                    width: self.width,
                },
            ));
            self.active = Some(self.strokes.len() - 1);
        }
        if (hit.dragged_by(egui::PointerButton::Primary)
            || hit.drag_stopped_by(egui::PointerButton::Primary))
            && let Some(index) = self.active
            && let Some((on, stroke)) = self.strokes.get_mut(index)
            && *on == page
            && stroke.points.len() < MAX_POINTS
            && let Some(pos) = hit.interact_pointer_pos()
        {
            let point = percent(rect, pos);
            if stroke.points.last() != Some(&point) {
                stroke.points.push(point);
            }
        }
        if hit.drag_stopped() || hit.clicked() {
            self.active = None;
        }
    }

    pub fn paint(&self, painter: &egui::Painter, page: usize, rect: Rect) {
        let painter = painter.with_clip_rect(rect);
        for (_, stroke) in self.strokes.iter().filter(|(on, _)| *on == page) {
            let width = stroke.width * rect.size().min_elem();
            if stroke.points.len() == 1 {
                painter.circle_filled(position(rect, stroke.points[0]), width * 0.5, stroke.color);
            } else {
                painter.add(Shape::line(
                    stroke
                        .points
                        .iter()
                        .map(|&point| position(rect, point))
                        .collect(),
                    egui::Stroke::new(width, stroke.color),
                ));
            }
        }
    }
}

fn percent(rect: Rect, point: Pos2) -> Pos2 {
    ((point - rect.min) / rect.size())
        .clamp(Vec2::ZERO, Vec2::splat(1.0))
        .to_pos2()
}

fn position(rect: Rect, point: Pos2) -> Pos2 {
    rect.min + point.to_vec2() * rect.size()
}

pub fn flatten(image: egui::ColorImage, strokes: &[Stroke]) -> LoadResult<Vec<u8>> {
    let [width, height] = image.size.map(|axis| axis as u32);
    let size = skia::IntSize::from_wh(width, height).ok_or("Invalid image dimensions.")?;
    let mut pixmap = skia::Pixmap::from_vec(
        image
            .pixels
            .iter()
            .flat_map(|pixel| pixel.to_array())
            .collect(),
        size,
    )
    .ok_or("Invalid image data.")?;
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(width as f32, height as f32));
    for stroke in strokes {
        let width = (stroke.width * rect.size().min_elem()).max(0.5);
        let mut paint = skia::Paint::default();
        let [r, g, b, a] = stroke.color.to_srgba_unmultiplied();
        paint.set_color_rgba8(r, g, b, a);
        let mut path = skia::PathBuilder::new();
        let first = position(rect, stroke.points[0]);
        if stroke.points.len() == 1 {
            path.push_circle(first.x, first.y, width * 0.5);
            if let Some(path) = path.finish() {
                pixmap.fill_path(
                    &path,
                    &paint,
                    skia::FillRule::Winding,
                    skia::Transform::identity(),
                    None,
                );
            }
        } else {
            path.move_to(first.x, first.y);
            for &point in &stroke.points[1..] {
                let point = position(rect, point);
                path.line_to(point.x, point.y);
            }
            if let Some(path) = path.finish() {
                let pen = skia::Stroke {
                    width,
                    line_cap: skia::LineCap::Round,
                    line_join: skia::LineJoin::Round,
                    ..Default::default()
                };
                pixmap.stroke_path(&path, &paint, &pen, skia::Transform::identity(), None);
            }
        }
    }
    pixmap.encode_png().map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_keep_relative_position_and_export_to_png() {
        let rect = Rect::from_min_size(egui::pos2(40., 20.), egui::vec2(200., 100.));
        let anchor = percent(rect, egui::pos2(140., 70.));
        assert_eq!(anchor, egui::pos2(0.5, 0.5));
        let stroke = Stroke {
            points: vec![anchor],
            color: Color32::RED,
            width: 0.15,
        };
        let image = egui::ColorImage::filled([80, 120], Color32::WHITE);
        let png = flatten(image, &[stroke]).unwrap();
        let png = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .unwrap()
            .to_rgba8();
        assert_eq!(png.get_pixel(40, 60).0, [255, 0, 0, 255]);
        assert_eq!(png.get_pixel(0, 0).0, [255, 255, 255, 255]);
    }
}
