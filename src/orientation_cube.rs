use ab_glyph::{Font as _, FontRef, PxScale, ScaleFont as _, point};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2, pos2, vec2};
use glam::{Quat, Vec3};

struct Face {
    name: &'static str,
    normal: Vec3,
    right: Vec3,
    up: Vec3,
}

const FACES: [Face; 6] = [
    Face {
        name: "Front",
        normal: Vec3::NEG_Y,
        right: Vec3::X,
        up: Vec3::Z,
    },
    Face {
        name: "Back",
        normal: Vec3::Y,
        right: Vec3::NEG_X,
        up: Vec3::Z,
    },
    Face {
        name: "Right",
        normal: Vec3::X,
        right: Vec3::Y,
        up: Vec3::Z,
    },
    Face {
        name: "Left",
        normal: Vec3::NEG_X,
        right: Vec3::NEG_Y,
        up: Vec3::Z,
    },
    Face {
        name: "Top",
        normal: Vec3::Z,
        right: Vec3::X,
        up: Vec3::Y,
    },
    Face {
        name: "Bottom",
        normal: Vec3::NEG_Z,
        right: Vec3::NEG_X,
        up: Vec3::Y,
    },
];

pub fn views() -> impl Iterator<Item = (&'static str, Vec3)> {
    FACES.iter().map(|face| (face.name, face.normal))
}

pub struct OrientationCube {
    labels: [egui::TextureHandle; 6],
}

pub enum CubeAction {
    Orbit(Vec2),
    Select(Vec3),
}

impl OrientationCube {
    pub fn new(ctx: &egui::Context) -> Self {
        let font = FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR)
            .expect("egui's bundled Hack font");
        let labels = FACES.each_ref().map(|face| {
            ctx.load_texture(
                format!("Cube {}", face.name),
                label_image(&font, &face.name.to_ascii_uppercase()),
                egui::TextureOptions::LINEAR,
            )
        });
        Self { labels }
    }

    pub fn show(
        &self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        rect: Rect,
        rotation: Quat,
    ) -> Option<CubeAction> {
        let hit = ui.interact(
            rect,
            ui.id().with("orientation-cube"),
            Sense::click_and_drag(),
        );
        let dragging = hit.dragged_by(egui::PointerButton::Primary);
        let cursor = if dragging {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            None
        } else {
            hit.hover_pos().or_else(|| hit.interact_pointer_pos())
        };
        let mut selected = None;
        // Face corners are stored in texture order: top-left, top-right,
        // bottom-right, bottom-left. Apply the same transform to the label.
        for (face, label) in FACES.iter().zip(&self.labels) {
            let normal = rotation * face.normal;
            if normal.z <= 0.01 {
                continue;
            }
            let n = face.normal;
            let r = face.right;
            let u = face.up;
            let corners = [n - r + u, n + r + u, n + r - u, n - r - u].map(|point| {
                let point = rotation * point;
                rect.center() + vec2(point.x, -point.y) * 28.0
            });
            let hovered = cursor.is_some_and(|point| contains(&corners, point));
            let light = normal.dot(Vec3::new(-0.2, 0.5, 0.8)).clamp(0.0, 1.0);
            let fill = if hovered {
                Color32::from_rgb(141, 200, 237)
            } else {
                let gray = 188 + (light * 46.0) as u8;
                Color32::from_rgb(gray - 4, gray, gray + 5)
            };
            paint_face(painter, &corners, fill);
            // Text on nearly edge-on faces would be too thin to read.
            if normal.z > 0.14 {
                paint_label(painter, label, &corners);
            }
            if hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                if hit.clicked_by(egui::PointerButton::Primary) {
                    selected = Some(CubeAction::Select(face.normal));
                }
            }
        }
        if dragging {
            Some(CubeAction::Orbit(crate::viewport_drag_delta(&hit)))
        } else {
            selected
        }
    }
}

fn paint_face(painter: &egui::Painter, corners: &[Pos2; 4], fill: Color32) {
    // Convex-path feathering uses mitered corners, which can extend far past
    // a nearly edge-on face. Let MSAA smooth the plain triangles instead.
    let mut mesh = egui::Mesh::default();
    for &point in corners {
        mesh.colored_vertex(point, fill);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));

    let edge = Stroke::new(0.9, Color32::from_rgb(101, 113, 127));
    for i in 0..corners.len() {
        painter.line_segment([corners[i], corners[(i + 1) % corners.len()]], edge);
    }
}

fn label_image(font: &FontRef<'_>, text: &str) -> egui::ColorImage {
    let scale = PxScale::from(64.0);
    let scaled = font.as_scaled(scale);
    let ids: Vec<_> = text.chars().map(|ch| scaled.glyph_id(ch)).collect();
    let padding = 3.0;
    let width = ids.iter().map(|&id| scaled.h_advance(id)).sum::<f32>();
    let mut image = egui::ColorImage::filled(
        [
            (width + padding * 2.0).ceil() as usize,
            (scaled.height() + padding * 2.0).ceil() as usize,
        ],
        Color32::TRANSPARENT,
    );
    let mut x = padding;
    for id in ids {
        let glyph = id.with_scale_and_position(scale, point(x, padding + scaled.ascent()));
        x += scaled.h_advance(id);
        if let Some(outlined) = font.outline_glyph(glyph) {
            let origin = outlined.px_bounds().min;
            outlined.draw(|x, y, coverage| {
                let x = origin.x as i32 + x as i32;
                let y = origin.y as i32 + y as i32;
                if x >= 0 && y >= 0 && (x as usize) < image.size[0] && (y as usize) < image.size[1]
                {
                    let alpha = (coverage * 255.0).round() as u8;
                    image.pixels[y as usize * image.size[0] + x as usize] =
                        Color32::from_white_alpha(alpha);
                }
            });
        }
    }
    image
}

fn paint_label(painter: &egui::Painter, texture: &egui::TextureHandle, corners: &[Pos2; 4]) {
    let aspect = texture.aspect_ratio();
    let height = 0.31_f32.min(0.82 / aspect);
    let size = vec2(height * aspect, height);
    let mut mesh = egui::Mesh::with_texture(texture.id());
    for uv in [
        pos2(0.0, 0.0),
        pos2(1.0, 0.0),
        pos2(1.0, 1.0),
        pos2(0.0, 1.0),
    ] {
        let on_face = (uv - pos2(0.5, 0.5)) * size + Vec2::splat(0.5);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: face_point(corners, on_face),
            uv,
            color: Color32::from_rgb(27, 38, 51),
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

fn face_point(corners: &[Pos2; 4], position: Vec2) -> Pos2 {
    corners[0] + (corners[1] - corners[0]) * position.x + (corners[3] - corners[0]) * position.y
}

fn contains(points: &[Pos2; 4], position: Pos2) -> bool {
    let mut signs = [false; 2];
    for i in 0..4 {
        let edge = points[(i + 1) % 4] - points[i];
        let delta = position - points[i];
        let side = edge.x * delta.y - edge.y * delta.x;
        signs[0] |= side > 0.0;
        signs[1] |= side < 0.0;
    }
    !signs[0] || !signs[1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_axes_follow_the_slanted_face() {
        let corners = [
            pos2(3.0, 1.0),
            pos2(6.0, 2.5),
            pos2(6.0, 5.5),
            pos2(3.0, 4.0),
        ];
        assert_eq!(face_point(&corners, vec2(0.5, 0.5)), pos2(4.5, 3.25));
        let baseline =
            face_point(&corners, vec2(0.75, 0.5)) - face_point(&corners, vec2(0.25, 0.5));
        assert_eq!(baseline, vec2(1.5, 0.75));
        assert!(contains(&corners, pos2(4.5, 3.25)));
        assert!(!contains(&corners, pos2(4.5, 1.0)));
    }

    #[test]
    fn edge_on_face_does_not_tessellate_past_its_outline() {
        let ctx = egui::Context::default();
        let corners = [
            pos2(50.0, 50.0),
            pos2(106.0, 50.0),
            pos2(162.0, 50.9),
            pos2(106.0, 50.9),
        ];
        let expected = Rect::from_points(&corners).expand(2.0);
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            paint_face(&painter, &corners, Color32::WHITE);
        });
        let primitives = ctx.tessellate(frame.shapes, frame.pixels_per_point);
        let vertices: Vec<_> = primitives
            .iter()
            .filter_map(|primitive| match &primitive.primitive {
                egui::epaint::Primitive::Mesh(mesh) => Some(mesh.vertices.iter()),
                _ => None,
            })
            .flatten()
            .collect();
        assert!(!vertices.is_empty());
        assert!(vertices.iter().all(|vertex| expected.contains(vertex.pos)));
    }
}
