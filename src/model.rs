use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use eframe::{
    egui::{self, CursorIcon, Rect, Sense, Vec2, vec2},
    glow,
};
use glam::{Mat3, Quat, Vec3};

use crate::{
    cad_renderer::{CadMesh, CadRenderer, CadView, Display},
    controls::Controls,
    dimensions::Dimensions,
    export::{Export, ExportTarget, Inventory},
    orientation_cube::{self, CubeAction, OrientationCube},
};

mod components;
mod pick;
mod section;

pub struct Model {
    mesh: Arc<CadMesh>,
    description: &'static str,
    rotation: Quat,
    turn: Option<ViewTurn>,
    offset: Vec2,
    zoom: f32,
    viewport_size: Vec2,
    dimensions: Box<Dimensions>,
    components: components::Panel,
    export: Export,
    section: section::Section,
    display: Display,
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
            section: section::Section::new(&mesh),
            display: Display::default(),
            mesh: Arc::new(mesh),
            description,
            rotation: camera(ISO),
            turn: None,
            offset: Vec2::ZERO,
            zoom: 1.0,
            viewport_size: Vec2::ZERO,
            dimensions: Box::default(),
            components: components::Panel::default(),
            export: Export::default(),
        }
    }

    pub fn can_export(&self) -> bool {
        self.export.available()
            && matches!(self.mesh.as_ref(), CadMesh::Step(g) if !g.components.is_empty())
    }

    pub fn request_export(&mut self, path: &Path) {
        if self.can_export()
            && let CadMesh::Step(g) = self.mesh.as_ref()
        {
            let tree = Inventory::snapshot(&g.components, &self.components.hidden);
            self.export.request(path, ExportTarget::Components(tree));
        }
    }

    pub fn show_export(&mut self, ui: &mut egui::Ui, path: &Path) {
        self.export.show_dialog(ui, path);
        self.export.feedback(ui);
    }

    pub fn selected_component(&self) -> Option<usize> {
        self.components.selected
    }

    pub fn component_pick_pending(&self) -> bool {
        self.components.pending.is_some()
    }

    pub fn apply_saved_visibility(&mut self, mask: &[bool], selection: Option<usize>) {
        if let CadMesh::Step(model) = self.mesh.as_ref() {
            let visibility = self
                .components
                .apply_saved_visibility(&model.components, mask);
            self.dimensions.set_visibility(visibility);
            if let Some(index) = selection {
                self.components.reveal(&model.components, index);
            }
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
        if let CadMesh::Step(model) = self.mesh.as_ref()
            && !model.components.is_empty()
        {
            let label = if self.components.visible.is_some() {
                "Components · filtered"
            } else {
                "Components"
            };
            if ui
                .toggle_value(&mut self.components.open, label)
                .on_hover_text("Select a component here or click a part in the model.")
                .changed()
            {
                self.components.cancel_pick();
            }
        }
        let plane = self.section.plane();
        let explosion = &mut self.display.explosion;
        if explosion.toolbar(ui, &self.mesh, self.section.enabled) {
            self.components.cancel_pick();
        }
        if !explosion.enabled {
            self.section.toolbar(ui);
        }
        if !self.section.enabled && !explosion.enabled {
            self.dimensions.toolbar(ui, &self.mesh);
        }
        self.display.toolbar(ui, &self.mesh);
        if self.section.plane() != plane || (!self.inspection_only() && self.dimensions.active()) {
            self.components.cancel_pick();
        }
    }

    fn inspection_only(&self) -> bool {
        self.section.enabled || self.display.explosion.enabled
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
        self.viewport_size.x > 0.0 && self.viewport_size.y > 0.0 && self.display.ready()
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
            CadView::new(
                Rect::from_min_size(egui::Pos2::ZERO, self.viewport_size),
                self.rotation,
                self.offset,
                self.zoom,
                self.section.plane(),
            ),
            self.components.visible.as_deref(),
            &self.display,
        )
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        renderer: &Arc<Mutex<CadRenderer>>,
        cube: &OrientationCube,
        controls: Controls,
    ) {
        let selected = match self.mesh.as_ref() {
            CadMesh::Step(model) => {
                let dimensions = (!self.inspection_only()).then_some(self.dimensions.as_ref());
                if let Some(mask) = self.components.show(ui, model, dimensions) {
                    self.dimensions.set_visibility(mask);
                }
                self.components.highlight(&model.components)
            }
            CadMesh::Triangles(_) => None,
        };
        let measuring = !self.inspection_only() && self.dimensions.picking();
        let selecting = (self.inspection_only() || !self.dimensions.active())
            && matches!(self.mesh.as_ref(), CadMesh::Step(model) if !model.components.is_empty());
        let sense = if measuring || selecting {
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

        let view = CadView::new(
            rect,
            self.rotation,
            self.offset,
            self.zoom,
            self.section.plane(),
        );
        let overlays_visible = rect.contains_rect(overlay);
        CadRenderer::draw(
            renderer,
            &painter,
            &self.mesh,
            view,
            selected,
            self.components.visible.clone(),
            &self.display,
        );
        let can_pick = |point| {
            (measuring || selecting)
                && rect.is_positive()
                && !pointer.dragged()
                && (!overlays_visible || !overlay.contains(point))
        };
        let cursor = pointer
            .hover_pos()
            .filter(|&point| measuring && can_pick(point));
        let click = pointer
            .interact_pointer_pos()
            .filter(|&point| pointer.clicked_by(egui::PointerButton::Primary) && can_pick(point));
        self.dimensions.hover(ui.ctx(), &self.mesh, view, cursor);
        if cursor.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        if let Some(cursor) = click {
            if selecting {
                self.components.pick(
                    ui.ctx(),
                    &self.mesh,
                    view.pick_ray(cursor),
                    self.section.plane(),
                    self.display.explosion.placements.clone(),
                );
            } else {
                self.dimensions.pick(ui, &self.mesh, view, cursor);
            }
        }
        if !self.inspection_only() {
            self.dimensions.paint(ui, &painter, view);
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
    #[test]
    fn standard_views_face_the_camera() {
        for (_, dir) in orientation_cube::views() {
            assert!((camera(dir) * dir).abs_diff_eq(Vec3::Z, 0.0001));
        }
    }

    #[test]
    fn view_turn_passes_through_an_intermediate_rotation() {
        let mut model = Model::new(
            CadMesh::Triangles(crate::mesh_files::TriangleMesh {
                triangles: vec![[Vec3::ZERO, Vec3::X, Vec3::Y]],
                min: glam::DVec3::ZERO,
                max: glam::DVec3::new(1.0, 1.0, 0.0),
                unit: crate::step::LengthUnit::Source,
            }),
            "Test",
        );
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
