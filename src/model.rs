use std::sync::{Arc, Mutex};

use eframe::{
    egui::{self, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Vec2, vec2},
    glow,
};
use glam::{Mat3, Quat, Vec3};

use crate::{
    cad_renderer::{CadMesh, CadRenderer, CadView},
    controls::Controls,
    orientation_cube::{self, CubeAction, OrientationCube},
    step::Geometry,
};

pub struct Model {
    mesh: Arc<CadMesh>,
    description: &'static str,
    rotation: Quat,
    turn: Option<ViewTurn>,
    offset: Vec2,
    zoom: f32,
    viewport_size: Vec2,
    measurement: Option<Measurement>,
}

#[derive(Clone, Copy)]
enum Measurement {
    Start,
    End(Vec3),
    Complete(Vec3, Vec3),
}

impl Measurement {
    fn pick(self, point: Vec3) -> Self {
        match self {
            Self::Start | Self::Complete(..) => Self::End(point),
            Self::End(first) => Self::Complete(first, point),
        }
    }

    fn paint(self, painter: &egui::Painter, view: CadView) {
        let marker = |point: Pos2| {
            painter.circle(point, 5.0, Color32::GOLD, Stroke::new(1.0, Color32::BLACK));
        };
        match self {
            Self::Start => {}
            Self::End(first) => marker(view.project(first)),
            Self::Complete(first, second) => {
                let points = [view.project(first), view.project(second)];
                painter.line_segment(points, Stroke::new(3.0, Color32::BLACK));
                painter.line_segment(points, Stroke::new(1.5, Color32::GOLD));
                for point in points {
                    marker(point);
                }
            }
        }
    }

    fn status(self, geometry: &Geometry) -> String {
        match self {
            Self::Start => "Click the first point on the surface".into(),
            Self::End(_) => "Click the second point on the surface".into(),
            Self::Complete(first, second) => {
                let distance =
                    first.as_dvec3().distance(second.as_dvec3()) * geometry.units_per_normalized;
                let value = if distance == 0.0 || (0.001..10_000.0).contains(&distance) {
                    format!("{distance:.3}")
                } else {
                    format!("{distance:.3e}")
                };
                format!(
                    "≈ {value} {} · Click to start again",
                    geometry.length_unit.label()
                )
            }
        }
    }
}

fn surface_point(geometry: &Geometry, view: CadView, cursor: Pos2) -> Option<Vec3> {
    let (origin, ray) = view.pick_ray(cursor);
    let position = |index: u32| Vec3::from_slice(&geometry.vertices[index as usize][..3]);
    let mut closest = 1.0;
    let mut hit = None;
    // Two-sided Möller–Trumbore intersections over the displayed triangles.
    for triangle in geometry.indices.chunks_exact(3) {
        let [a, b, c] = [triangle[0], triangle[1], triangle[2]].map(position);
        let ab = b - a;
        let ac = c - a;
        let p = ray.cross(ac);
        let determinant = ab.dot(p);
        if determinant == 0.0 {
            continue;
        }
        let from_a = origin - a;
        let u = from_a.dot(p) / determinant;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = from_a.cross(ab);
        let v = ray.dot(q) / determinant;
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let t = ac.dot(q) / determinant;
        if (0.0..closest).contains(&t) {
            closest = t;
            hit = Some(a + ab * u + ac * v);
        }
    }
    hit
}

const ISO: Vec3 = Vec3::new(1.0, -1.0, 1.0);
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
    pub fn new(mesh: CadMesh, description: &'static str) -> Self {
        Self {
            mesh: Arc::new(mesh),
            description,
            rotation: camera(ISO),
            turn: None,
            offset: Vec2::ZERO,
            zoom: 1.0,
            viewport_size: Vec2::ZERO,
            measurement: None,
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

    fn orbit(&mut self, delta: Vec2) {
        self.turn = None;
        self.rotation = (Quat::from_rotation_x(delta.y * 0.009)
            * Quat::from_rotation_y(delta.x * 0.009)
            * self.rotation)
            .normalize();
    }

    pub fn move_spacemouse(&mut self, [x, y, z, rx, ry, rz]: [f32; 6]) {
        self.offset += vec2(x, -y) * 520.0;
        self.zoom = (self.zoom * (-z * 1.8).exp()).clamp(0.1, 25.0);
        let turn = Vec3::new(rx, ry, rz) * 2.4;
        if turn != Vec3::ZERO {
            self.turn = None;
            self.rotation = (Quat::from_scaled_axis(turn) * self.rotation).normalize();
        }
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui) {
        if ui.button("Fit").clicked() {
            self.offset = Vec2::ZERO;
            self.zoom = 1.0;
        }
        ui.weak(self.description);
        if let CadMesh::Step(geometry) = &*self.mesh {
            if ui
                .selectable_label(self.measurement.is_some(), "Measure")
                .on_hover_text("Pick two points on the displayed mesh for an approximate distance.")
                .clicked()
            {
                self.measurement = self.measurement.is_none().then_some(Measurement::Start);
            }
            if let Some(measurement) = self.measurement {
                ui.label(measurement.status(geometry));
            }
        }
    }

    fn view_menu(&mut self, ui: &mut egui::Ui, time: f64) {
        ui.menu_button("View", |ui| {
            for (name, dir) in std::iter::once(("Isometric", ISO)).chain(orientation_cube::views())
            {
                if ui.button(name).clicked() {
                    self.turn_to(dir, time);
                    ui.close();
                }
            }
        });
    }

    pub fn can_print(&self) -> bool {
        self.viewport_size.x > 0.0 && self.viewport_size.y > 0.0
    }

    pub fn print_view(
        &self,
        gl: &glow::Context,
        renderer: &Mutex<CadRenderer>,
    ) -> Result<image::RgbImage, String> {
        if !self.can_print() {
            return Err("The CAD viewport is not visible.".into());
        }
        renderer.lock().map_err(|error| error.to_string())?.capture(
            gl,
            &self.mesh,
            self.viewport_size,
            self.rotation,
            self.offset,
            self.zoom,
        )
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        renderer: &Arc<Mutex<CadRenderer>>,
        cube: &OrientationCube,
        controls: Controls,
    ) {
        let sense = if self.measurement.is_some() {
            Sense::click_and_drag()
        } else {
            Sense::drag()
        };
        let (rect, pointer) = ui.allocate_exact_size(ui.available_size(), sense);
        self.viewport_size = rect.size();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 8.0, ui.visuals().extreme_bg_color);

        let view_rect = Rect::from_min_size(
            rect.right_top() + vec2(-124.0, 8.0),
            vec2(116.0, ui.spacing().interact_size.y),
        );
        let cube_rect = Rect::from_min_size(view_rect.left_bottom(), vec2(116.0, 108.0));
        let overlay = view_rect.union(cube_rect);
        let (time, shift) = ui.input(|input| (input.time, input.modifiers.shift));
        let delta = crate::viewport_drag_delta(&pointer);
        self.advance_turn(time);
        if controls.orbiting(&pointer, shift) {
            self.orbit(delta);
        } else if controls.panning(&pointer, shift) {
            self.offset += delta;
        }
        if pointer.hovered()
            && pointer
                .hover_pos()
                .is_some_and(|point| !overlay.contains(point))
        {
            let scroll = ui.input(|input| input.smooth_scroll_delta.y);
            self.zoom = (self.zoom * (controls.zoom_delta(scroll) * 0.004).exp()).clamp(0.1, 25.0);
        }

        let view = CadView::new(rect, self.rotation, self.offset, self.zoom);
        let overlays_visible = rect.contains_rect(overlay);
        CadRenderer::draw(renderer, &painter, &self.mesh, view);
        if let (Some(measurement), CadMesh::Step(geometry)) = (&mut self.measurement, &*self.mesh) {
            let can_pick =
                |point| rect.is_positive() && (!overlays_visible || !overlay.contains(point));
            if pointer.hover_pos().is_some_and(can_pick) {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            }
            if pointer.clicked_by(egui::PointerButton::Primary)
                && let Some(cursor) = pointer
                    .interact_pointer_pos()
                    .filter(|&point| can_pick(point))
                && let Some(point) = surface_point(geometry, view, cursor)
            {
                *measurement = measurement.pick(point);
                // The toolbar has already been laid out this frame.
                ui.ctx().request_repaint();
            }
            measurement.paint(&painter, view);
        }
        if overlays_visible {
            let mut view_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("cad-view-menu")
                    .max_rect(view_rect)
                    .layout(egui::Layout::top_down(egui::Align::Center)),
            );
            self.view_menu(&mut view_ui, time);
            if let Some(action) = cube.show(ui, &painter, cube_rect, self.rotation) {
                match action {
                    CubeAction::Orbit(delta) => self.orbit(delta),
                    CubeAction::Select(view) => self.turn_to(view, time),
                }
                ui.ctx().request_repaint();
            }
        }
        if self.turn.is_some() {
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::step::LengthUnit;
    use egui::pos2;

    fn geometry(triangles: &[[Vec3; 3]]) -> Geometry {
        let vertices: Vec<_> = triangles
            .iter()
            .flatten()
            .map(|&Vec3 { x, y, z }| [x, y, z, 0.0, 0.0, 1.0])
            .collect();
        Geometry {
            indices: (0..vertices.len() as u32).collect(),
            vertices,
            coarse: false,
            units_per_normalized: 25.0,
            length_unit: LengthUnit::Millimeters,
        }
    }

    #[test]
    fn picks_nearest_visible_triangle_through_a_rotated_panned_zoomed_view() {
        let rotation = camera(ISO);
        let triangle = |depth| {
            [(-0.5, -0.4), (0.6, -0.4), (-0.5, 0.7)]
                .map(|(x, y)| rotation.conjugate() * Vec3::new(x, y, depth))
        };
        let [a, b, c] = triangle(0.6);
        let geometry = geometry(&[triangle(-0.6), [a, c, b], triangle(2.2), [a; 3]]);
        let rect = Rect::from_min_size(pos2(20.0, 40.0), vec2(400.0, 200.0));
        let view = CadView::new(rect, rotation, vec2(30.0, -20.0), 1.5);
        let cursor = pos2(230.2, 133.2); // view-space (-0.15, -0.1)
        let expected = rotation.conjugate() * Vec3::new(-0.15, -0.1, 0.6);
        let hit = surface_point(&geometry, view, cursor).unwrap();
        assert!(hit.abs_diff_eq(expected, 1e-5));
        assert!(view.project(hit).distance(cursor) < 1e-4);
        // Inside the projected triangle bounds but outside the triangle itself.
        assert!(surface_point(&geometry, view, pos2(316.0, 40.0)).is_none());
    }

    #[test]
    fn two_surface_picks_report_scaled_three_dimensional_distance() {
        let first = Vec3::new(0.0, 0.0, -0.3);
        let second = Vec3::new(0.3, 0.0, 0.1);
        let triangle = |point| {
            [
                Vec3::new(-0.1, -0.1, 0.0),
                Vec3::new(0.1, -0.1, 0.0),
                Vec3::Y * 0.1,
            ]
            .map(|offset| point + offset)
        };
        let geometry = geometry(&[triangle(first), triangle(second)]);
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 200.0));
        let view = CadView::new(rect, Quat::IDENTITY, Vec2::ZERO, 1.0);
        let pick = |point| surface_point(&geometry, view, view.project(point)).unwrap();
        let measure = Measurement::Start.pick(pick(first)).pick(pick(second));
        assert!(measure.status(&geometry).starts_with("≈ 12.500 mm"));
        assert!(
            matches!(measure.pick(pick(second)), Measurement::End(point) if point.abs_diff_eq(second, 1e-5))
        );
    }

    #[test]
    fn standard_views_face_the_camera() {
        for (_, dir) in orientation_cube::views() {
            assert!((camera(dir) * dir).abs_diff_eq(Vec3::Z, 0.0001));
        }
    }

    #[test]
    fn view_turn_passes_through_an_intermediate_rotation() {
        let mut model = Model::new(CadMesh::Triangles(Vec::new()), "Test");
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
