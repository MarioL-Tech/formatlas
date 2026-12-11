use std::f32::consts::TAU;

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, Sense, Shape, Stroke, vec2,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Back,
    Toggle,
    Forward,
}

pub struct Transport<'a> {
    pub time: &'a str,
    pub playing: bool,
    pub ended: bool,
    pub ready: bool,
    pub seekable: bool,
}

pub fn show(ui: &mut egui::Ui, state: Transport<'_>, volume: &mut f64) -> Option<Command> {
    let group_width = 42.0 + 46.0 + 42.0 + 2.0 * ui.spacing().item_spacing.x;
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(width, 42.0), Sense::hover());
    let group = Rect::from_center_size(row.center(), vec2(group_width, row.height()));
    let mut center = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("transport-buttons")
            .max_rect(group)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let mut command = None;
    for (action, enabled, size) in [
        (Command::Back, state.seekable, vec2(42.0, 34.0)),
        (Command::Toggle, state.ready, vec2(46.0, 38.0)),
        (Command::Forward, state.seekable, vec2(42.0, 34.0)),
    ] {
        if button(&mut center, action, &state, size, enabled) {
            command = Some(action);
        }
    }

    let side_row = if width >= 410.0 {
        row
    } else {
        ui.allocate_exact_size(vec2(width, 25.0), Sense::hover()).0
    };
    let clock = ui.painter_at(side_row).text(
        side_row.left_center() + vec2(4.0, 0.0),
        Align2::LEFT_CENTER,
        state.time,
        FontId::monospace(11.0),
        ui.visuals().text_color(),
    );
    let mut volume_rect = side_row;
    volume_rect.min.x = if width >= 410.0 {
        group.right() + 10.0
    } else {
        clock.right() + 12.0
    };
    if volume_rect.is_positive() {
        let mut right = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("transport-volume")
                .max_rect(volume_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        right.spacing_mut().slider_width = (volume_rect.width() - 54.0).clamp(28.0, 110.0);
        let slider = right
            .add_enabled(
                state.ready,
                egui::Slider::new(volume, 0.0..=1.0)
                    .show_value(false)
                    .trailing_fill(true),
            )
            .on_hover_text("Volume");
        let label = right.weak("Volume");
        slider.labelled_by(label.id);
    }
    command
}

fn button(
    ui: &mut egui::Ui,
    action: Command,
    state: &Transport<'_>,
    size: egui::Vec2,
    enabled: bool,
) -> bool {
    let label = match action {
        Command::Back => "Back 10 seconds",
        Command::Forward => "Forward 10 seconds",
        Command::Toggle if state.playing => "Pause",
        Command::Toggle if state.ended => "Replay",
        Command::Toggle => "Play",
    };
    let response = ui
        .add_enabled_ui(enabled, |ui| ui.allocate_exact_size(size, Sense::click()).1)
        .inner;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let painter = ui.painter();
    let style = ui.style().interact(&response);
    let main = action == Command::Toggle;
    let fill = if main && enabled && !response.hovered() {
        ui.visuals().selection.bg_fill
    } else {
        style.weak_bg_fill
    };
    painter.rect_filled(response.rect, if main { 18.0 } else { 12.0 }, fill);
    if response.has_focus() {
        painter.rect_stroke(
            response.rect,
            12.0,
            Stroke::new(1.0, ui.visuals().hyperlink_color),
            egui::StrokeKind::Inside,
        );
    }
    let center = response.rect.center();
    let foreground = style.fg_stroke.color;
    match action {
        Command::Toggle if state.playing => {
            for dx in [-3.6, 3.6] {
                painter.rect_filled(
                    Rect::from_center_size(center + vec2(dx, 0.0), vec2(3.2, 14.0)),
                    1.0,
                    foreground,
                );
            }
        }
        Command::Toggle => {
            painter.add(Shape::convex_polygon(
                [
                    center + vec2(-4.5, -8.0),
                    center + vec2(8.0, 0.0),
                    center + vec2(-4.5, 8.0),
                ]
                .to_vec(),
                foreground,
                Stroke::NONE,
            ));
        }
        Command::Back | Command::Forward => {
            jump_icon(painter, center, action == Command::Forward, foreground)
        }
    }
    if response.hovered() && enabled {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.on_hover_text(label).clicked()
}

fn jump_icon(painter: &egui::Painter, center: Pos2, forward: bool, color: Color32) {
    let sign = if forward { 1.0 } else { -1.0 };
    let arc = |t: f32| {
        let angle = TAU * (0.03 + t * 0.78);
        center + vec2(sign * angle.cos(), angle.sin()) * 10.5
    };
    let stroke = Stroke::new(1.25, color);
    painter.add(Shape::line(
        (0..=18).map(|i| arc(i as f32 / 18.0)).collect(),
        stroke,
    ));
    let tip = arc(1.0);
    let direction = (tip - arc(0.94)).normalized();
    for side in [-1.0, 1.0] {
        painter.line_segment(
            [tip, tip - direction * 3.6 + direction.rot90() * side * 2.3],
            stroke,
        );
    }
    painter.text(
        center + vec2(0.0, 0.9),
        Align2::CENTER_CENTER,
        "10",
        FontId::monospace(9.0),
        color,
    );
}
