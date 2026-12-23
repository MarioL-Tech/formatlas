//! Temporary measurements belong to a single open viewer, never to its file.
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, vec2};
use std::sync::atomic::{AtomicUsize, Ordering};

const MAX_PINS: usize = 32;
const MAX_NOTE: usize = 80;

pub struct Pins<T>(Vec<(T, Annotation)>);

pub struct Annotation {
    id: egui::Id,
    offset: Vec2,
    note: String,
}

impl Annotation {
    fn new() -> Self {
        // Text edit history and drag state must never follow a reused list slot.
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self {
            id: egui::Id::new(("measurement-pin", NEXT.fetch_add(1, Ordering::Relaxed))),
            offset: Vec2::ZERO,
            note: String::new(),
        }
    }

    fn edit(&mut self, ui: &mut egui::Ui) {
        ui.add(
            egui::TextEdit::singleline(&mut self.note)
                .id(self.id.with("note"))
                .hint_text("Add a note…")
                .desired_width(240.0)
                .char_limit(MAX_NOTE),
        )
        .on_hover_text("Up to 80 characters. Delete the text to clear the note.");
    }
}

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
            self.0.push((reading.clone(), Annotation::new()));
            pinned = true;
        }
        if !self.0.is_empty() {
            let button = ui.button(format!("Pinned ({})", self.0.len()));
            egui::Popup::menu(&button)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.weak("Notes stay in this tab only.");
                    if ui.button("Clear all pins").clicked() {
                        self.0.clear();
                        ui.close();
                    }
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(280.0)
                        .show(ui, |ui| {
                            self.0.retain_mut(|(reading, annotation)| {
                                let remove = ui
                                    .horizontal(|ui| {
                                        let remove = ui.button("Remove").clicked();
                                        ui.label(title(reading));
                                        remove
                                    })
                                    .inner;
                                annotation.edit(ui);
                                ui.separator();
                                !remove
                            });
                        });
                });
        }
        pinned
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&T, &mut Annotation)> {
        self.0
            .iter_mut()
            .map(|(reading, annotation)| (&*reading, annotation))
    }
}

fn label_layout(text: &str, note: &str, width: f32) -> egui::text::LayoutJob {
    let note = note.trim();
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        FontId::proportional(13.0),
        Color32::GOLD,
        f32::INFINITY,
    );
    if !note.is_empty() {
        job.wrap.max_width = (width - 22.0).clamp(60.0, 260.0);
        job.append(
            &format!("\n{note}"),
            0.0,
            egui::TextFormat::simple(FontId::proportional(12.0), Color32::WHITE),
        );
    }
    job
}

pub fn label(
    ui: &egui::Ui,
    painter: &egui::Painter,
    text: &str,
    anchor: Pos2,
    angle_origin: Option<Pos2>,
    pin: Option<&mut Annotation>,
) {
    let note = pin.as_ref().map_or("", |pin| pin.note.as_str());
    let galley = painter.layout_job(label_layout(text, note, painter.clip_rect().width()));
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
    if let Some(pin) = pin {
        let offset = &mut pin.offset;
        position = constrain(default_position + *offset);
        let response = ui
            .interact(
                bounds(position).intersect(clip),
                pin.id,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_separate_from_the_measured_value() {
        let value = "Ø 12 mm";
        let layout = label_layout(value, "  Prüfen: ±0.1  ", 190.0);
        assert_eq!(layout.text, "Ø 12 mm\nPrüfen: ±0.1");
        assert_eq!(layout.sections.len(), 2);
        assert_eq!(&layout.text[layout.sections[0].byte_range.clone()], value);
        assert_eq!(layout.sections[0].format.color, Color32::GOLD);
        assert_eq!(layout.sections[1].format.color, Color32::WHITE);
        assert!(layout.wrap.max_width < 190.0);
        for empty in ["", "  "] {
            let plain = label_layout(value, empty, 190.0);
            assert_eq!(plain.text, value);
            assert_eq!(plain.sections.len(), 1);
            assert_eq!(plain.wrap.max_width, f32::INFINITY);
        }
    }

    #[test]
    fn long_notes_wrap_without_changing_plain_label_metrics() {
        let mut fonts = egui::text::Fonts::new(2048, Default::default(), Default::default());
        for scale in [1.0, 1.5, 2.0] {
            let mut view = fonts.with_pixels_per_point(scale);
            let value = "8 mm";
            let plain =
                view.layout_no_wrap(value.into(), FontId::proportional(13.0), Color32::GOLD);
            for width in [140.0, 320.0, 800.0] {
                let unmarked = view.layout_job(label_layout(value, "", width));
                assert_eq!(plain.size(), unmarked.size());
                let marked = view.layout_job(label_layout(value, &"W".repeat(MAX_NOTE), width));
                assert!(marked.size().x <= width - 12.0);
                assert!(marked.rows.len() > 2);
                assert!(!marked.elided);
            }
        }
    }

    #[test]
    fn removing_an_identical_reading_keeps_the_other_pin_and_its_note() {
        let mut pins = Pins(vec![
            ("8 mm", Annotation::new()),
            ("8 mm", Annotation::new()),
        ]);
        let first = pins.0[0].1.id;
        let second = pins.0[1].1.id;
        assert_ne!(first, second);
        let (_, note) = pins.iter_mut().nth(1).unwrap();
        note.note = "Right shaft".into();
        note.offset = vec2(20.0, -5.0);
        pins.0.remove(0);
        let (reading, pin) = pins.iter_mut().next().unwrap();
        assert_eq!(*reading, "8 mm");
        assert_eq!(pin.id, second);
        assert_eq!(pin.note, "Right shaft");
        assert_eq!(pin.offset, vec2(20.0, -5.0));
        let fresh = Annotation::new();
        assert_ne!(fresh.id, first);
        assert_ne!(fresh.id, second);
        assert!(fresh.note.is_empty());
    }
}
