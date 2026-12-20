use std::{collections::HashMap, fmt};

use crate::measurements::{self, Pins};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use resvg::{tiny_skia, usvg};

#[derive(Clone, Copy, Debug, PartialEq)]
enum NativeMeasurement {
    Line { length: f64 },
    Circle { radius: f64 },
    Arc { radius: f64, sweep_degrees: f64 },
}

impl fmt::Display for NativeMeasurement {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn number(value: f64) -> String {
            if (0.001..1e6).contains(&value) {
                format!("{value:.5}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .into()
            } else {
                format!("{value:.5e}")
            }
        }
        match *self {
            Self::Line { length } => write!(out, "Line · Length {}", number(length)),
            Self::Circle { radius } => write!(
                out,
                "Circle · Ø {} · R {}",
                number(2.0 * radius),
                number(radius)
            ),
            Self::Arc {
                radius,
                sweep_degrees,
            } => write!(
                out,
                "Arc · R {} · {}°",
                number(radius),
                number(sweep_degrees)
            ),
        }
    }
}

struct Entity {
    value: NativeMeasurement,
    points: Vec<Pos2>, // placed stroke centerline in raster pixels
    bounds: Rect,
    stroke_radius: f32,
}

pub struct Geometry {
    entities: Vec<Entity>,
    size: Vec2,
}

fn parse_metadata(bytes: &[u8]) -> Option<HashMap<String, NativeMeasurement>> {
    if bytes.len() > 256 * 1024 {
        return None;
    }
    let mut lines = std::str::from_utf8(bytes).ok()?.lines();
    if lines.next()? != "1" {
        return None;
    }
    let mut values = HashMap::new();
    fn positive(field: &str) -> Option<f64> {
        let n = field.parse::<f64>().ok()?;
        (n > 0.0 && n.is_finite()).then_some(n)
    }
    for line in lines {
        let mut fields = line.split_ascii_whitespace();
        let handle = fields.next()?;
        if values.len() == 2048
            || !(1..=16).contains(&handle.len())
            || !handle.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        let kind = fields.next()?;
        let n = positive(fields.next()?)?;
        let value = match kind {
            "L" => NativeMeasurement::Line { length: n },
            "C" if (2.0 * n).is_finite() => NativeMeasurement::Circle { radius: n },
            "A" => {
                let sweep_degrees = positive(fields.next()?)?;
                if sweep_degrees > 360.0 {
                    return None;
                }
                NativeMeasurement::Arc {
                    radius: n,
                    sweep_degrees,
                }
            }
            _ => return None,
        };
        if fields.next().is_some() || values.insert(handle.into(), value).is_some() {
            return None;
        }
    }
    (!values.is_empty()).then_some(values)
}

impl Geometry {
    pub fn from_svg(
        tree: &usvg::Tree,
        metadata: &[u8],
        scale: f32,
        size: [u32; 2],
    ) -> Option<Self> {
        let mut metadata = parse_metadata(metadata)?;
        let size = vec2(size[0] as f32, size[1] as f32);
        let mut entities = Vec::new();
        fn visit(group: &usvg::Group, f: &mut impl FnMut(&usvg::Path)) {
            for node in group.children() {
                match node {
                    usvg::Node::Group(child) => visit(child, f),
                    usvg::Node::Path(path) => f(path),
                    _ => (),
                }
            }
        }
        visit(tree.root(), &mut |path| {
            if let Some(handle) = path.id().strip_prefix("dxf-measure-")
                && let Some(value) = metadata.remove(handle)
                && let Some(entity) = placed_entity(path, value, scale, size)
            {
                entities.push(entity);
            }
        });
        (metadata.is_empty() && !entities.is_empty()).then_some(Self { entities, size })
    }

    fn screen(&self, pixel: Pos2, image: Rect) -> Pos2 {
        image.min + (pixel.to_vec2() / self.size) * image.size()
    }

    fn pick(&self, cursor: Pos2, image: Rect) -> Option<Hit> {
        let factor = image.width() / self.size.x;
        let pixel = ((cursor - image.min) / image.size() * self.size).to_pos2();
        let mut best = None;
        let mut best_distance = f32::INFINITY;
        for (index, entity) in self.entities.iter().enumerate() {
            let tolerance = 5.0 / factor + entity.stroke_radius;
            if !entity.bounds.expand(tolerance).contains(pixel) {
                continue;
            }
            for segment in entity.points.windows(2) {
                let point = closest_point(pixel, segment[0], segment[1]);
                let distance = point.distance(pixel);
                if distance <= tolerance && distance <= best_distance {
                    best_distance = distance;
                    best = Some(Hit {
                        index,
                        anchor_uv: (point.to_vec2() / self.size).to_pos2(),
                    });
                }
            }
        }
        best
    }
}

fn placed_entity(
    path: &usvg::Path,
    value: NativeMeasurement,
    scale: f32,
    size: Vec2,
) -> Option<Entity> {
    use tiny_skia::PathSegment::{CubicTo, LineTo, MoveTo};

    // resvg applies the parsed SVG (including viewBox alignment) and then the
    // same raster scale as below. Preserve the actual, possibly rounded path.
    let transform = path.abs_transform().post_scale(scale, scale);
    let place = |mut point: tiny_skia::Point| {
        transform.map_point(&mut point);
        (point.x.abs() <= 4.0 * size.max_elem() && point.y.abs() <= 4.0 * size.max_elem())
            .then_some(pos2(point.x, point.y))
    };
    let mut points = Vec::new();
    let is_line = matches!(value, NativeMeasurement::Line { .. });
    let mut segments = path.data().segments();
    let MoveTo(start) = segments.next()? else {
        return None;
    };
    points.push(place(start)?);
    for (count, segment) in segments.enumerate() {
        if count == 16 || points.len() > 1024 {
            return None;
        }
        match segment {
            LineTo(end) if is_line && count == 0 => points.push(place(end)?),
            CubicTo(c1, c2, end) if !is_line => {
                let curve = egui::epaint::CubicBezierShape::from_points_stroke(
                    [*points.last()?, place(c1)?, place(c2)?, place(end)?],
                    false,
                    Color32::TRANSPARENT,
                    Stroke::NONE,
                );
                points.extend(curve.flatten(Some(0.1)).into_iter().skip(1));
            }
            _ => return None, // not the expected single LINE or cubic CIRCLE/ARC path
        }
    }
    let bounds = Rect::from_points(&points);
    let stroke_radius = path.stroke()?.width().get() * transform.sx.hypot(transform.ky) / 2.0;
    if !stroke_radius.is_finite()
        || points.len() > 1024
        || !(bounds.width() > 0.0 || bounds.height() > 0.0)
        || !bounds.intersects(Rect::from_min_size(Pos2::ZERO, size))
    {
        return None;
    }
    Some(Entity {
        value,
        points,
        bounds,
        stroke_radius,
    })
}

fn closest_point(point: Pos2, start: Pos2, end: Pos2) -> Pos2 {
    let line = end - start;
    if line == Vec2::ZERO {
        start
    } else {
        start + line * ((point - start).dot(line) / line.length_sq()).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy)]
struct Hit {
    index: usize,
    anchor_uv: Pos2,
}

#[derive(Clone)]
struct Selection {
    hit: Hit,
    text: String,
}

pub struct MeasureMode {
    geometry: Geometry,
    selected: Option<Selection>,
    pins: Pins<Selection>,
    pub enabled: bool,
}

impl MeasureMode {
    pub fn new(geometry: Geometry) -> Self {
        Self {
            geometry,
            selected: None,
            pins: Pins::default(),
            enabled: false,
        }
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui) {
        if ui
            .toggle_value(&mut self.enabled, "Measure")
            .on_hover_text(
                "Click a supported line, circle or arc. Lengths are in original drawing units.",
            )
            .changed()
            && !self.enabled
        {
            self.selected = None;
        }
        if self
            .pins
            .toolbar(ui, self.selected.as_ref(), |selection| &selection.text)
        {
            self.selected = None;
        }
    }

    pub fn show(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        image: Rect,
        painter: &egui::Painter,
    ) {
        let hovered = if self.enabled && response.hovered() && !response.dragged() {
            response
                .hover_pos()
                .filter(|p| image.contains(*p))
                .and_then(|p| self.geometry.pick(p, image))
        } else {
            None
        };
        if self.enabled && response.clicked() {
            self.selected = response
                .interact_pointer_pos()
                .filter(|p| image.contains(*p))
                .and_then(|p| self.geometry.pick(p, image))
                .map(|hit| Selection {
                    hit,
                    text: self.geometry.entities[hit.index].value.to_string(),
                });
        }
        let paint = |hit: &Hit, color| {
            let entity = &self.geometry.entities[hit.index];
            let points = entity
                .points
                .iter()
                .map(|&p| self.geometry.screen(p, image))
                .collect();
            painter.add(egui::Shape::line(points, Stroke::new(2.5, color)));
        };
        if let Some(hovered) = &hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            paint(hovered, Color32::LIGHT_BLUE);
        }
        let draw = |selection: &Selection, pin: Option<(usize, &mut Vec2)>| {
            paint(&selection.hit, Color32::GOLD);
            let anchor = image.min + selection.hit.anchor_uv.to_vec2() * image.size();
            painter.circle_filled(anchor, 3.0, Color32::GOLD);
            measurements::label(ui, painter, &selection.text, anchor, None, pin);
        };
        for (index, reading, offset) in self.pins.iter_mut() {
            draw(reading, Some((index, offset)));
        }
        if let Some(selected) = &self.selected {
            draw(selected, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_dxf_measurement_metadata() {
        for invalid in [
            "2\n1 L 3",
            "1\nXYZ L 3",
            "1\n1 L NaN",
            "1\n1 L 0",
            "1\n1 C 1e308",
            "1\n1 A 3 361",
            "1\n1 A 3",
            "1\n1 L 3 extra",
            "1\n1 L 3\n1 C 4",
        ] {
            assert!(parse_metadata(invalid.as_bytes()).is_none(), "{invalid}");
        }
    }

    #[test]
    fn dxf_measure_viewport_distinguishes_click_and_drag() {
        let ctx = egui::Context::default();
        let image = Rect::from_min_size(pos2(20.0, 20.0), vec2(200.0, 150.0));
        let points = vec![pos2(20.0, 60.0), pos2(140.0, 60.0)];
        let value = NativeMeasurement::Line { length: 10.0 };
        let mut mode = MeasureMode::new(Geometry {
            size: image.size(),
            entities: vec![Entity {
                value,
                bounds: Rect::from_points(&points),
                points,
                stroke_radius: 0.5,
            }],
        });
        mode.enabled = true;
        let frame = |mode: &mut MeasureMode, event: Option<egui::Event>| {
            let events = event.into_iter().collect();
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let response = ui.interact(
                            image,
                            ui.id().with("viewport"),
                            egui::Sense::click_and_drag(),
                        );
                        mode.show(ui, &response, image, &ui.painter_at(image));
                    });
                },
            )
        };
        let click = |pos, pressed| {
            Some(egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            })
        };
        let cursor = pos2(100.0, 80.0);
        frame(&mut mode, None);
        let output = frame(&mut mode, Some(egui::Event::PointerMoved(cursor)));
        assert_eq!(
            output.platform_output.cursor_icon,
            egui::CursorIcon::PointingHand
        );
        frame(&mut mode, click(cursor, true));
        frame(&mut mode, click(cursor, false));
        let selection = mode.selected.as_ref().unwrap();
        assert_eq!(selection.text, "Line · Length 10");
        assert_eq!(selection.hit.anchor_uv, pos2(0.4, 0.4));

        let empty = pos2(100.0, 145.0);
        frame(&mut mode, click(cursor, true));
        frame(&mut mode, Some(egui::Event::PointerMoved(empty)));
        frame(&mut mode, click(empty, false));
        assert!(mode.selected.is_some());
        frame(&mut mode, click(empty, true));
        frame(&mut mode, click(empty, false));
        assert!(mode.selected.is_none());
    }

    #[test]
    #[ignore = "requires the ezdxf helper on PATH"]
    fn picks_only_supported_real_dxf_strokes_at_native_values() {
        let path = std::fs::canonicalize("tests/fixtures/dxf-measure.dxf").unwrap();
        let (image, geometry) = crate::loaders::dxf(&path).unwrap().model.unwrap();
        let geometry = geometry.unwrap();
        let values = geometry
            .entities
            .iter()
            .map(|e| e.value)
            .collect::<Vec<_>>();
        assert_eq!(
            values,
            [
                NativeMeasurement::Line { length: 5.0 },
                NativeMeasurement::Circle { radius: 2.0 },
                NativeMeasurement::Arc {
                    radius: 5.0,
                    sweep_degrees: 40.0
                },
            ]
        );
        assert!(image.height() > image.width());
        for (index, entity) in geometry.entities.iter().enumerate() {
            for point in &entity.points {
                // Compare the overlay geometry against the actual non-background raster ink.
                let (x, y) = (point.x as usize, point.y as usize);
                assert!(
                    image.pixels[y * image.width() + x].r() > 200,
                    "{} at {x},{y}",
                    entity.value
                );
            }
            for image_rect in [
                Rect::from_min_size(pos2(13.0, 27.0), geometry.size * 0.3),
                Rect::from_min_size(pos2(-180.0, 240.0), geometry.size * 2.0),
            ] {
                let point = entity.points[entity.points.len() / 2];
                let screen = geometry.screen(point, image_rect);
                let hit = geometry.pick(screen, image_rect).unwrap();
                assert_eq!(hit.index, index);
                assert!(
                    (image_rect.min + hit.anchor_uv.to_vec2() * image_rect.size()).distance(screen)
                        < 0.01
                );
                if matches!(entity.value, NativeMeasurement::Circle { .. }) {
                    assert!(
                        geometry
                            .pick(
                                geometry.screen(entity.bounds.center(), image_rect),
                                image_rect
                            )
                            .is_none()
                    );
                }
            }
        }
    }
}
