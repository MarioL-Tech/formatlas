use eframe::egui::{self, Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2, pos2, vec2};
use glam::{Mat3, Quat, Vec3};

use crate::loaders::Mesh;

pub struct Model {
    mesh: Mesh,
    rotation: Quat,
    offset: Vec2,
    zoom: f32,
    rendered: Option<(CameraView, egui::TextureHandle)>,
}

#[derive(Clone, Copy, PartialEq)]
struct CameraView {
    size: [usize; 2],
    rotation: Quat,
    offset: Vec2,
    zoom: f32,
}

const ISO: Vec3 = Vec3::new(1.0, -1.0, 0.85);
const VIEWS: [(&str, Vec3, Vec3, Vec3); 6] = [
    ("Front", Vec3::NEG_Y, Vec3::X, Vec3::Z),
    ("Back", Vec3::Y, Vec3::NEG_X, Vec3::Z),
    ("Right", Vec3::X, Vec3::Y, Vec3::Z),
    ("Left", Vec3::NEG_X, Vec3::NEG_Y, Vec3::Z),
    ("Top", Vec3::Z, Vec3::X, Vec3::Y),
    ("Bottom", Vec3::NEG_Z, Vec3::NEG_X, Vec3::Y),
];

fn camera(eye: Vec3) -> Quat {
    let eye = eye.normalize();
    let up = if eye.z.abs() > 0.99 { Vec3::Y } else { Vec3::Z };
    let right = up.cross(eye).normalize();
    Quat::from_mat3(&Mat3::from_cols(right, eye.cross(right), eye).transpose())
}

fn project(point: Vec3, origin: Pos2, scale: f32) -> Pos2 {
    origin + vec2(point.x, -point.y) * scale
}

impl Model {
    pub fn new(mesh: Mesh) -> Self {
        Self {
            mesh,
            rotation: camera(ISO),
            offset: Vec2::ZERO,
            zoom: 1.0,
            rendered: None,
        }
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui) {
        if ui.button("Fit").clicked() {
            self.offset = Vec2::ZERO;
            self.zoom = 1.0;
        }
        ui.menu_button("View", |ui| {
            for (name, dir) in std::iter::once(("Isometric", ISO))
                .chain(VIEWS.iter().map(|(name, dir, _, _)| (*name, *dir)))
            {
                if ui.button(name).clicked() {
                    self.rotation = camera(dir);
                    ui.close();
                }
            }
        });
        ui.label("Drag to orbit · Right-drag to pan · Scroll to zoom");
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        let (rect, pointer) = ui.allocate_exact_size(ui.available_size(), Sense::drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 8.0, ui.visuals().extreme_bg_color);

        let cube_rect =
            Rect::from_min_size(rect.right_top() + vec2(-112.0, 10.0), vec2(100.0, 96.0));
        let cube = ui.interact(cube_rect, ui.id().with("orientation-cube"), Sense::click());
        let delta = ui.input(|input| input.pointer.delta());
        if pointer.dragged_by(egui::PointerButton::Primary) {
            self.rotation = (Quat::from_rotation_x(delta.y * 0.009)
                * Quat::from_rotation_y(delta.x * 0.009)
                * self.rotation)
                .normalize();
        } else if pointer.dragged_by(egui::PointerButton::Secondary) {
            self.offset += delta;
        }
        if pointer.hovered() && !cube.hovered() {
            let scroll = ui.input(|input| input.smooth_scroll_delta.y);
            self.zoom = (self.zoom * (scroll * 0.004).exp()).clamp(0.1, 25.0);
        }

        let faces = self.cube_faces(cube_rect);
        let hovered_face = cube.hover_pos().and_then(|point| {
            faces
                .iter()
                .position(|(_, _, points)| contains(points, point))
        });
        if cube.clicked()
            && let Some(point) = cube.interact_pointer_pos()
            && let Some((_, eye, _)) = faces.iter().find(|(_, _, points)| contains(points, point))
        {
            self.rotation = camera(*eye);
            ui.ctx().request_repaint();
        }

        if rect.is_positive() {
            // Bound the software render size and reuse the image until the
            // camera or viewport changes. The orientation cube remains vector UI.
            let resolution = ui
                .ctx()
                .pixels_per_point()
                .min(1024.0 / rect.width().max(rect.height()));
            let view = CameraView {
                size: [rect.width(), rect.height()]
                    .map(|side| (side * resolution).round().max(1.0) as usize),
                rotation: self.rotation,
                offset: self.offset * resolution,
                zoom: self.zoom,
            };
            match &mut self.rendered {
                Some((previous, texture)) if *previous != view => {
                    texture.set(render(&self.mesh, view), egui::TextureOptions::LINEAR);
                    *previous = view;
                }
                None => {
                    self.rendered = Some((
                        view,
                        ui.ctx().load_texture(
                            "STEP model",
                            render(&self.mesh, view),
                            egui::TextureOptions::LINEAR,
                        ),
                    ))
                }
                _ => {}
            }
            if let Some((_, texture)) = &self.rendered {
                painter.image(
                    texture.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        }

        if rect.contains_rect(cube_rect) {
            painter.rect_filled(cube_rect, 8.0, Color32::from_rgb(28, 36, 47));
            for (index, (name, _, points)) in faces.iter().enumerate() {
                let fill = if hovered_face == Some(index) {
                    Color32::from_rgb(52, 114, 156)
                } else {
                    Color32::from_rgb(69, 84, 105)
                };
                painter.add(Shape::convex_polygon(
                    points.to_vec(),
                    fill,
                    Stroke::new(1.0, Color32::from_rgb(190, 208, 222)),
                ));
                let label = points[0].lerp(points[2], 0.5);
                let area = cross(points[1] - points[0], points[3] - points[0]).abs();
                if area > 390.0 {
                    painter.text(
                        label,
                        egui::Align2::CENTER_CENTER,
                        *name,
                        egui::FontId::proportional(11.0),
                        Color32::WHITE,
                    );
                }
            }
        }
    }

    fn cube_faces(&self, rect: Rect) -> Vec<(&'static str, Vec3, [Pos2; 4])> {
        VIEWS
            .iter()
            .filter(|&&(_, dir, _, _)| (self.rotation * dir).z > 0.01)
            .map(|&(name, dir, right, up)| {
                let points = [
                    dir - right - up,
                    dir + right - up,
                    dir + right + up,
                    dir - right + up,
                ];
                (
                    name,
                    dir,
                    points.map(|p| project(self.rotation * p, rect.center(), 23.0)),
                )
            })
            .collect()
    }
}

fn render(mesh: &[[Vec3; 3]], view: CameraView) -> egui::ColorImage {
    let [width, height] = view.size;
    let mut image = egui::ColorImage::filled(view.size, Color32::TRANSPARENT);
    let mut depth = vec![f32::NEG_INFINITY; width * height];
    let center = pos2(width as f32 * 0.5, height as f32 * 0.5) + view.offset;
    let scale = width.min(height) as f32 * 0.44 * view.zoom;
    for triangle in mesh {
        let [a, b, c] = triangle.map(|p| view.rotation * p);
        let [pa, pb, pc] = [a, b, c].map(|p| project(p, center, scale));
        let area = cross(pb - pa, pc - pa);
        if area.abs() < 0.001 {
            continue;
        }
        let normal = (b - a).cross(c - a).normalize_or_zero();
        let facing = normal.dot(Vec3::new(0.25, 0.4, 0.88)).abs();
        let shade = |base: f32| (base * (0.36 + 0.64 * facing).min(1.0)) as u8;
        let color = Color32::from_rgb(shade(124.0), shade(189.0), shade(230.0));
        let min = pa.min(pb).min(pc);
        let max = pa.max(pb).max(pc);
        let x_range = (min.x.floor() as usize).min(width)..(max.x.ceil() as usize).min(width);
        let y_range = (min.y.floor() as usize).min(height)..(max.y.ceil() as usize).min(height);
        let inverse_area = area.recip();
        for y in y_range {
            for x in x_range.clone() {
                let point = pos2(x as f32 + 0.5, y as f32 + 0.5);
                let u = cross(pb - point, pc - point) * inverse_area;
                let v = cross(pc - point, pa - point) * inverse_area;
                let w = 1.0 - u - v;
                if u.min(v).min(w) >= -0.00001 {
                    let z = u * a.z + v * b.z + w * c.z;
                    let pixel = y * width + x;
                    if z > depth[pixel] {
                        depth[pixel] = z;
                        image.pixels[pixel] = color;
                    }
                }
            }
        }
    }
    image
}

fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

fn contains(points: &[Pos2; 4], position: Pos2) -> bool {
    let mut signs = [false; 2];
    for i in 0..4 {
        let side = cross(points[(i + 1) % 4] - points[i], position - points[i]);
        signs[0] |= side > 0.0;
        signs[1] |= side < 0.0;
    }
    !signs[0] || !signs[1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_views_face_the_camera() {
        for (_, dir, _, _) in VIEWS {
            assert!((camera(dir) * dir).abs_diff_eq(Vec3::Z, 0.0001));
        }
    }

    #[test]
    fn cube_face_hit_test() {
        let points = [
            pos2(0.0, 0.0),
            pos2(3.0, 0.0),
            pos2(3.0, 3.0),
            pos2(0.0, 3.0),
        ];
        assert!(contains(&points, pos2(1.0, 1.0)));
        assert!(!contains(&points, pos2(4.0, 1.0)));
    }

    #[test]
    fn near_surface_hides_far_surface_in_both_input_orders() {
        let far = [
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::Y,
        ];
        let near = [
            far[0] + Vec3::Z,
            far[1] + Vec3::Z * 0.1,
            far[2] + Vec3::Z * 0.5,
        ];
        let view = CameraView {
            size: [32, 32],
            rotation: Quat::IDENTITY,
            offset: Vec2::ZERO,
            zoom: 1.0,
        };
        let center = 16 * 32 + 16;
        let expected = render(&[near], view).pixels[center];
        assert_ne!(expected, Color32::TRANSPARENT);
        assert_ne!(expected, render(&[far], view).pixels[center]);
        assert_eq!(expected, render(&[near, far], view).pixels[center]);
        assert_eq!(expected, render(&[far, near], view).pixels[center]);
    }
}
