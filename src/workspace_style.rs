use std::path::Path;

use eframe::egui::{self, Color32, CornerRadius, FontId, Stroke, TextStyle, pos2, vec2};

use crate::{Kind, kind};

pub fn configure(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        let dark = style.visuals.dark_mode;
        let color = |night: [u8; 3], day: [u8; 3]| {
            let [r, g, b] = if dark { night } else { day };
            Color32::from_rgb(r, g, b)
        };
        let surface = color([20, 29, 42], [244, 247, 252]);
        let raised = color([28, 40, 56], [232, 239, 248]);
        let edge = color([49, 65, 87], [204, 215, 232]);
        let foreground = color([230, 239, 252], [29, 43, 62]);
        let accent = color([112, 187, 255], [22, 91, 165]);
        let selection = color([34, 69, 108], [206, 229, 255]);

        style.spacing.item_spacing = vec2(8.0, 7.0);
        style.spacing.button_padding = vec2(9.0, 5.0);
        style.spacing.interact_size.y = 25.0;
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(20.0));
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(14.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(13.0));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(11.0));

        let visuals = &mut style.visuals;
        visuals.panel_fill = color([14, 21, 32], [248, 250, 254]);
        visuals.window_fill = surface;
        visuals.window_stroke = Stroke::new(1.0, edge);
        visuals.faint_bg_color = surface;
        visuals.extreme_bg_color = color([9, 15, 23], [255, 255, 255]);
        visuals.hyperlink_color = accent;
        visuals.selection.bg_fill = selection;
        visuals.selection.stroke.color = foreground;
        visuals.widgets.noninteractive.bg_stroke.color = edge;
        visuals.widgets.noninteractive.fg_stroke.color = foreground;
        for (widget, fill) in [
            (&mut visuals.widgets.inactive, raised),
            (
                &mut visuals.widgets.hovered,
                color([41, 58, 80], [219, 231, 246]),
            ),
            (&mut visuals.widgets.active, selection),
            (&mut visuals.widgets.open, selection),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke.color = edge;
            widget.fg_stroke.color = foreground;
            widget.corner_radius = CornerRadius::same(6);
        }
    });
}

pub fn brand(ui: &mut egui::Ui) {
    let (mark, _) = ui.allocate_exact_size(vec2(27.0, 27.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(mark, 8.0, ui.visuals().selection.bg_fill);
    let color = ui.visuals().hyperlink_color;
    for (offset, width) in [(0.0, 11.0), (4.0, 8.0), (8.0, 5.0)] {
        let start = mark.min + vec2(8.0, 9.0 + offset);
        painter.line_segment([start, start + vec2(width, 0.0)], Stroke::new(1.6, color));
    }
    ui.label(egui::RichText::new("Formatlas").strong().size(17.0));
}

pub fn file_color(path: &Path, ui: &egui::Ui) -> Color32 {
    let dark = ui.visuals().dark_mode;
    let [r, g, b] = match (kind(path), dark) {
        (Some(Kind::Pdf), true) => [255, 162, 143],
        (Some(Kind::Pdf), false) => [158, 53, 38],
        (
            Some(
                Kind::Cad(_)
                | Kind::SolidWorksAssembly
                | Kind::CatProduct
                | Kind::Creo
                | Kind::Converted(_)
                | Kind::Stl
                | Kind::Obj
                | Kind::ThreeMf
                | Kind::Gltf
                | Kind::Dxf,
            ),
            true,
        ) => [109, 223, 199],
        (
            Some(
                Kind::Cad(_)
                | Kind::SolidWorksAssembly
                | Kind::CatProduct
                | Kind::Creo
                | Kind::Converted(_)
                | Kind::Stl
                | Kind::Obj
                | Kind::ThreeMf
                | Kind::Gltf
                | Kind::Dxf,
            ),
            false,
        ) => [12, 107, 89],
        (Some(Kind::Media), true) => [203, 169, 255],
        (Some(Kind::Media), false) => [105, 61, 166],
        (Some(Kind::Document(_) | Kind::Docx), true) => [144, 209, 146],
        (Some(Kind::Document(_) | Kind::Docx), false) => [51, 104, 51],
        (Some(Kind::Svg | Kind::Raster), _) => return ui.visuals().hyperlink_color,
        (None, _) => return ui.visuals().weak_text_color(),
    };
    Color32::from_rgb(r, g, b)
}

pub fn folder(painter: &egui::Painter, rect: egui::Rect, accent: Color32) {
    let origin = rect.min;
    let body = egui::Rect::from_min_size(
        origin + vec2(0.0, 5.0),
        vec2(rect.width(), rect.height() - 5.0),
    );
    painter.rect_filled(body, 3.0, accent.gamma_multiply(0.20));
    painter.line_segment(
        [origin + vec2(1.0, 5.0), origin + vec2(1.0, 2.0)],
        Stroke::new(1.2, accent),
    );
    painter.line_segment(
        [origin + vec2(1.0, 2.0), origin + vec2(8.0, 2.0)],
        Stroke::new(1.2, accent),
    );
    painter.rect_stroke(
        body,
        3.0,
        Stroke::new(1.2, accent),
        egui::StrokeKind::Inside,
    );
}

pub fn tab_dot(ui: &mut egui::Ui, path: &Path) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 14.0), egui::Sense::hover());
    ui.painter().circle_filled(
        pos2(rect.center().x, rect.center().y),
        3.0,
        file_color(path, ui),
    );
}
