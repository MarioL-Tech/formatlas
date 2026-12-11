use eframe::egui::{self, PointerButton, Response};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Drag {
    Left,
    Middle,
    Right,
    ShiftLeft,
    ShiftMiddle,
    ShiftRight,
}

impl Drag {
    const ALL: [Self; 6] = [
        Self::Left,
        Self::Middle,
        Self::Right,
        Self::ShiftLeft,
        Self::ShiftMiddle,
        Self::ShiftRight,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Left => "Left drag",
            Self::Middle => "Middle drag",
            Self::Right => "Right drag",
            Self::ShiftLeft => "Shift + left drag",
            Self::ShiftMiddle => "Shift + middle drag",
            Self::ShiftRight => "Shift + right drag",
        }
    }

    fn active(self, response: &Response, shift: bool) -> bool {
        let button = match self {
            Self::Left | Self::ShiftLeft => PointerButton::Primary,
            Self::Middle | Self::ShiftMiddle => PointerButton::Middle,
            Self::Right | Self::ShiftRight => PointerButton::Secondary,
        };
        let shifted = matches!(self, Self::ShiftLeft | Self::ShiftMiddle | Self::ShiftRight);
        response.dragged_by(button) && (shift == shifted)
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct Controls {
    orbit: Drag,
    pan: Drag,
    invert_wheel: bool,
    #[serde(skip)]
    editor_open: bool,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            orbit: Drag::ShiftMiddle,
            pan: Drag::Middle,
            invert_wheel: false,
            editor_open: false,
        }
    }
}

impl Controls {
    pub fn edit(&mut self, ui: &mut egui::Ui) {
        if ui.button("Controls").clicked() {
            self.editor_open = true;
        }
        if !self.editor_open {
            return;
        }
        let dialog = egui::Modal::new(ui.id().with("cad-controls")).show(ui.ctx(), |ui| {
            ui.heading("CAD controls");
            ui.horizontal(|ui| {
                if ui.button("Fusion 360 preset").clicked() {
                    *self = Self {
                        editor_open: true,
                        ..Self::default()
                    };
                }
                if ui.button("Formatlas original preset").clicked() {
                    *self = Self {
                        orbit: Drag::Left,
                        pan: Drag::Right,
                        invert_wheel: false,
                        editor_open: true,
                    };
                }
            });
            ui.separator();
            let orbit = pick(ui, "Orbit", self.orbit);
            if orbit != self.orbit {
                if orbit == self.pan {
                    self.pan = self.orbit;
                }
                self.orbit = orbit;
            }
            let pan = pick(ui, "Pan", self.pan);
            if pan != self.pan {
                if pan == self.orbit {
                    self.orbit = self.pan;
                }
                self.pan = pan;
            }
            ui.checkbox(&mut self.invert_wheel, "Reverse wheel zoom");
            ui.add_space(6.0);
            ui.button("Done").clicked()
        });
        if dialog.inner || dialog.should_close() {
            self.editor_open = false;
        }
    }

    pub fn hint(self) -> String {
        format!(
            "{} to orbit · {} to pan · Wheel to zoom",
            self.orbit.label(),
            self.pan.label()
        )
    }

    pub fn orbiting(self, response: &Response, shift: bool) -> bool {
        self.orbit.active(response, shift)
    }

    pub fn panning(self, response: &Response, shift: bool) -> bool {
        self.pan.active(response, shift)
    }

    pub fn zoom_delta(self, wheel: f32) -> f32 {
        if self.invert_wheel { -wheel } else { wheel }
    }
}

fn pick(ui: &mut egui::Ui, action: &str, mut selected: Drag) -> Drag {
    egui::ComboBox::from_label(action)
        .selected_text(selected.label())
        .show_ui(ui, |ui| {
            for drag in Drag::ALL {
                ui.selectable_value(&mut selected, drag, drag.label());
            }
        });
    selected
}
