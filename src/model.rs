use std::sync::{Arc, Mutex};

use eframe::egui::{self, Rect, Sense, Vec2, vec2};
use glam::{Mat3, Quat, Vec3};

use crate::{
    cad_renderer::CadRenderer,
    loaders::Mesh,
    orientation_cube::{self, OrientationCube},
};

pub struct Model {
    mesh: Arc<Mesh>,
    rotation: Quat,
    turn: Option<ViewTurn>,
    offset: Vec2,
    zoom: f32,
}

const ISO: Vec3 = Vec3::new(1.0, -1.0, 0.85);
const TURN_SECONDS: f64 = 0.32;

struct ViewTurn {
    from: Quat,
    to: Quat,
    started: f64,
}

impl ViewTurn {
    fn sample(&self, time: f64) -> (Quat, bool) {
        let progress = ((time - self.started) / TURN_SECONDS).clamp(0.0, 1.0) as f32;
        if progress >= 1.0 {
            return (self.to, true);
        }
        let eased = progress * progress * (3.0 - 2.0 * progress);
        (self.from.slerp(self.to, eased), false)
    }
}

fn camera(eye: Vec3) -> Quat {
    let eye = eye.normalize();
    let up = if eye.z.abs() > 0.99 { Vec3::Y } else { Vec3::Z };
    let right = up.cross(eye).normalize();
    Quat::from_mat3(&Mat3::from_cols(right, eye.cross(right), eye).transpose())
}

impl Model {
    pub fn new(mesh: Mesh) -> Self {
        Self {
            mesh: Arc::new(mesh),
            rotation: camera(ISO),
            turn: None,
            offset: Vec2::ZERO,
            zoom: 1.0,
        }
    }

    fn advance_turn(&mut self, time: f64) {
        if let Some(turn) = &self.turn {
            let (rotation, done) = turn.sample(time);
            self.rotation = rotation;
            if done {
                self.turn = None;
            }
        }
    }

    fn turn_to(&mut self, view: Vec3, time: f64) {
        self.advance_turn(time);
        let target = camera(view);
        if self.rotation.dot(target).abs() >= 0.99999 {
            self.rotation = target;
            self.turn = None;
        } else {
            self.turn = Some(ViewTurn {
                from: self.rotation,
                to: target,
                started: time,
            });
        }
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui) {
        if ui.button("Fit").clicked() {
            self.offset = Vec2::ZERO;
            self.zoom = 1.0;
        }
        ui.menu_button("View", |ui| {
            for (name, dir) in std::iter::once(("Isometric", ISO)).chain(orientation_cube::views())
            {
                if ui.button(name).clicked() {
                    self.turn_to(dir, ui.input(|input| input.time));
                    ui.close();
                }
            }
        });
        ui.label("Drag to orbit · Right-drag to pan · Scroll to zoom");
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        renderer: &Arc<Mutex<CadRenderer>>,
        cube: &OrientationCube,
    ) {
        let (rect, pointer) = ui.allocate_exact_size(ui.available_size(), Sense::drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 8.0, ui.visuals().extreme_bg_color);

        let cube_rect =
            Rect::from_min_size(rect.right_top() + vec2(-124.0, 8.0), vec2(116.0, 108.0));
        let (time, delta) = ui.input(|input| (input.time, input.pointer.delta()));
        self.advance_turn(time);
        if pointer.dragged_by(egui::PointerButton::Primary) {
            self.turn = None;
            self.rotation = (Quat::from_rotation_x(delta.y * 0.009)
                * Quat::from_rotation_y(delta.x * 0.009)
                * self.rotation)
                .normalize();
        } else if pointer.dragged_by(egui::PointerButton::Secondary) {
            self.offset += delta;
        }
        if pointer.hovered()
            && pointer
                .hover_pos()
                .is_some_and(|point| !cube_rect.contains(point))
        {
            let scroll = ui.input(|input| input.smooth_scroll_delta.y);
            self.zoom = (self.zoom * (scroll * 0.004).exp()).clamp(0.1, 25.0);
        }

        CadRenderer::draw(
            renderer,
            &painter,
            rect,
            &self.mesh,
            self.rotation,
            self.offset,
            self.zoom,
        );
        if rect.contains_rect(cube_rect)
            && let Some(view) = cube.show(ui, &painter, cube_rect, self.rotation)
        {
            self.turn_to(view, time);
        }
        if self.turn.is_some() {
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_views_face_the_camera() {
        for (_, dir) in orientation_cube::views() {
            assert!((camera(dir) * dir).abs_diff_eq(Vec3::Z, 0.0001));
        }
    }

    #[test]
    fn view_turn_passes_through_an_intermediate_rotation() {
        let mut model = Model::new(Vec::new());
        let start = model.rotation;
        model.turn_to(Vec3::Z, 1.0);
        model.advance_turn(1.0);
        assert!(model.rotation.abs_diff_eq(start, 0.0001));
        model.advance_turn(1.0 + TURN_SECONDS / 2.0);
        let middle = model.rotation;
        assert!(middle.dot(start).abs() < 0.999);
        assert!(middle.dot(camera(Vec3::Z)).abs() < 0.999);
        model.turn_to(Vec3::X, 1.0 + TURN_SECONDS / 2.0);
        assert!(model.rotation.abs_diff_eq(middle, 0.0001));
        model.advance_turn(1.0 + 2.0 * TURN_SECONDS);
        assert!(model.rotation.abs_diff_eq(camera(Vec3::X), 0.0001));
        assert!(model.turn.is_none());
    }
}
