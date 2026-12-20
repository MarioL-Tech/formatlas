//! Temporary measurements belong to a single open viewer, never to its file.
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, vec2};

const MAX_PINS: usize = 32;

pub struct Pins<T>(Vec<(T, Vec2)>);

impl<T> Default for Pins<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: Clone> Pins<T> {
    /// Returns true when the current reading was pinned and can be cleared.
    pub fn toolbar(
        &mut self,
        ui: &mut egui::Ui,
        current: Option<&T>,
        title: impl Fn(&T) -> &str,
    ) -> bool {
        let mut pinned = false;
        if let Some(reading) = current
            && ui
                .add_enabled(self.0.len() < MAX_PINS, egui::Button::new("Pin"))
                .on_hover_text("Keep this measurement in this tab. Drag its label to move it.")
                .on_disabled_hover_text("Remove a pin to add another measurement.")
                .clicked()
        {
            self.0.push((reading.clone(), Vec2::ZERO));
            pinned = true;
        }
        if !self.0.is_empty() {
            ui.menu_button(format!("Pinned ({})", self.0.len()), |ui| {
                if ui.button("Clear all pins").clicked() {
                    self.0.clear();
                    ui.close();
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(280.0)
                    .show(ui, |ui| {
                        self.0.retain(|(reading, _)| {
                            ui.horizontal(|ui| {
                                let remove = ui.button("Remove").clicked();
                                ui.label(title(reading));
                                !remove
                            })
                            .inner
                        });
                    });
            });
        }
        pinned
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (usize, &T, &mut Vec2)> {
        self.0
            .iter_mut()
            .enumerate()
            .map(|(i, (reading, offset))| (i, &*reading, offset))
    }
}

pub fn label(
    ui: &egui::Ui,
    painter: &egui::Painter,
    text: &str,
    anchor: Pos2,
    angle_origin: Option<Pos2>,
    pin: Option<(usize, &mut Vec2)>,
) {
    let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(13.0), Color32::GOLD);
    let default_position = if let Some(origin) = angle_origin {
        // Place the label beyond the arc, not over the corner.
        let outward = (anchor - origin).normalized();
        anchor + outward * (galley.size().length() * 0.5 + 8.0) - galley.size() * 0.5
    } else {
        anchor + vec2(8.0, -galley.size().y - 6.0)
    };
    let bounds = |pos| Rect::from_min_size(pos, galley.size()).expand2(vec2(5.0, 3.0));
    let clip = painter.clip_rect();
    let inset = clip.shrink(6.0);
    // Keep a visible anchor's label readable after pan/zoom without
    // overwriting the user's preferred offset when it hits the viewport.
    let constrain = |pos: Pos2| {
        if clip.contains(anchor)
            && inset.width() >= galley.size().x
            && inset.height() >= galley.size().y
        {
            pos.clamp(inset.min, inset.max - galley.size())
        } else {
            pos
        }
    };
    let mut position = constrain(default_position);
    if let Some((index, offset)) = pin {
        position = constrain(default_position + *offset);
        let response = ui
            .interact(
                bounds(position).intersect(clip),
                ui.id().with(("measurement-label", index)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::Grab);
        if response.dragged_by(egui::PointerButton::Primary) {
            position = constrain(position + crate::viewport_drag_delta(&response));
            *offset = position - default_position;
        }
        if *offset != Vec2::ZERO {
            painter.line_segment(
                [anchor, bounds(position).center()],
                Stroke::new(1.0, Color32::GOLD),
            );
        }
    }
    painter.rect_filled(
        bounds(position),
        4.0,
        Color32::from_rgba_unmultiplied(11, 16, 23, 235),
    );
    painter.galley(position, galley, Color32::GOLD);
}
