use eframe::egui;
use glam::{Vec3, Vec4};

use crate::cad_renderer::CadMesh;

pub(super) struct Section {
    pub enabled: bool,
    bounds: [Vec3; 2],
    axis: usize,
    percent: f32,
    flipped: bool,
}

impl Section {
    pub fn new(mesh: &CadMesh) -> Self {
        let bounds = match mesh {
            CadMesh::Step(model) => model.display_bounds,
            CadMesh::Triangles(mesh) => {
                let half = ((mesh.max - mesh.min) * (0.5 / mesh.scale())).as_vec3();
                [-half, half]
            }
        };
        let axis = (bounds[1] - bounds[0]).max_position();
        Self {
            enabled: false,
            bounds,
            axis,
            percent: 50.0,
            flipped: false,
        }
    }

    // Clip in the model's normalized coordinate frame, before camera rotation.
    pub fn plane(&self) -> Vec4 {
        if !self.enabled {
            return Vec4::ZERO;
        }
        let [lo, hi] = self.bounds;
        let offset = lo[self.axis] + (hi[self.axis] - lo[self.axis]) * (self.percent / 100.0);
        let normal = [Vec3::X, Vec3::Y, Vec3::Z][self.axis];
        let plane = normal.extend(-offset);
        if self.flipped { -plane } else { plane }
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.toggle_value(&mut self.enabled, "Section")
            .on_hover_text("Cut away one side of the model. Measurements pause while sectioning.");
        if !self.enabled {
            return;
        }
        for (i, label) in ["X", "Y", "Z"].into_iter().enumerate() {
            ui.add_enabled_ui(self.bounds[0][i] < self.bounds[1][i], |ui| {
                ui.selectable_value(&mut self.axis, i, label);
            });
        }
        ui.add(egui::Slider::new(&mut self.percent, 0.0..=100.0).suffix("%"))
            .on_hover_text("Plane position along the complete model, from minimum to maximum");
        ui.toggle_value(&mut self.flipped, "Flip");
        if ui.button("Center").clicked() {
            self.percent = 50.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_uses_asymmetric_model_extents_and_reverses_at_the_same_position() {
        let mut cut = Section {
            enabled: true,
            bounds: [Vec3::new(-0.75, -0.5, 0.0), Vec3::new(0.25, 0.5, 0.5)],
            axis: 0,
            percent: 25.0,
            flipped: false,
        };
        for (axis, coordinate) in [-0.5, -0.25, 0.125].into_iter().enumerate() {
            cut.axis = axis;
            let plane = cut.plane();
            assert_eq!(plane[axis], 1.0);
            assert_eq!(plane.w, -coordinate);
            cut.flipped = true;
            assert_eq!(cut.plane(), -plane);
            cut.flipped = false;
        }
        cut.enabled = false;
        assert_eq!(cut.plane(), Vec4::ZERO);
    }
}
