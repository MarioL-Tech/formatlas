use std::path::{Path, PathBuf};

use eframe::egui::{self, Align2, FontId, Rect, RichText, Stroke, pos2, vec2};

use crate::{kind, name, workspace_style};

struct Entry {
    path: PathBuf,
    title: String,
    folded: String,
    directory: bool,
}

pub struct Browser {
    pub folder: PathBuf,
    pub visible: bool,
    entries: Vec<Entry>,
    location: String,
    filter: String,
    selected: Option<PathBuf>,
}

impl Browser {
    pub fn new() -> Self {
        let mut browser = Self {
            folder: PathBuf::new(),
            visible: true,
            entries: Vec::new(),
            location: String::new(),
            filter: String::new(),
            selected: None,
        };
        if let Some(path) = home().or_else(|| std::env::current_dir().ok()) {
            let _ = browser.browse(&path);
        }
        browser
    }

    pub fn browse(&mut self, path: &Path) -> Result<(), String> {
        let path = path.canonicalize().map_err(|error| error.to_string())?;
        let mut entries: Vec<_> = std::fs::read_dir(&path)
            .map_err(|error| error.to_string())?
            .filter_map(Result::ok)
            .map(|entry| {
                let path = entry.path();
                let title = name(&path);
                Entry {
                    folded: title.to_lowercase(),
                    title,
                    directory: path.is_dir(),
                    path,
                }
            })
            .collect();
        entries.sort_by(|a, b| {
            b.directory
                .cmp(&a.directory)
                .then_with(|| a.folded.cmp(&b.folded))
                .then_with(|| a.title.cmp(&b.title))
        });
        if path != self.folder {
            self.selected = None;
            self.filter.clear();
        }
        self.location = path.to_string_lossy().into_owned();
        self.folder = path;
        self.entries = entries;
        Ok(())
    }

    pub fn show(&mut self, ui: &mut egui::Ui, active: Option<&Path>) -> Option<PathBuf> {
        let mut open = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Explorer").strong().size(16.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(RichText::new("LOCAL").size(10.0));
            });
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Home")
                .on_hover_text("Go to home folder")
                .clicked()
            {
                open = home();
            }
            if let Some(parent) = self.folder.parent()
                && ui
                    .button("Up")
                    .on_hover_text("Go to parent folder")
                    .clicked()
            {
                open = Some(parent.to_owned());
            }
            if ui.button("Refresh").clicked() {
                open = Some(self.folder.clone());
            }
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let margin = egui::Margin::symmetric(7, 4);
            let width =
                (ui.available_width() - 42.0 - ui.spacing().item_spacing.x - margin.sum().x)
                    .max(48.0);
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.location)
                    .hint_text("Folder or file path")
                    .margin(margin)
                    .desired_width(width),
            );
            if ui
                .add_sized(
                    [42.0, ui.spacing().interact_size.y],
                    egui::Button::new("Go"),
                )
                .clicked()
                || (field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
            {
                open = Some(self.folder.join(self.location.trim()));
            }
        });
        ui.separator();
        ui.add(
            egui::TextEdit::singleline(&mut self.filter)
                .hint_text("Filter this folder…")
                .desired_width(f32::INFINITY),
        );
        let query = self.filter.trim().to_lowercase();
        let visible: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| entry.folded.contains(&query))
            .collect();
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                vec2(
                    (ui.available_width() - 76.0).max(42.0),
                    ui.spacing().interact_size.y,
                ),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(name(&self.folder)).strong())
                            .truncate(),
                    )
                    .on_hover_text(self.folder.display().to_string());
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(format!("{} items", visible.len()));
            });
        });
        if visible.is_empty() {
            ui.weak(if query.is_empty() {
                "This folder is empty."
            } else {
                "No matching files."
            });
        }
        egui::ScrollArea::vertical()
            .id_salt(&self.folder)
            .auto_shrink(false)
            .show_rows(ui, 31.0, visible.len(), |ui, rows| {
                for entry in &visible[rows] {
                    let active = active == Some(entry.path.as_path());
                    let selected = active || self.selected.as_ref() == Some(&entry.path);
                    let response = ui
                        .push_id(&entry.path, |ui| row(ui, entry, selected, active))
                        .inner;
                    if response.double_clicked()
                        || (response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                    {
                        open = Some(entry.path.clone());
                    } else if response.clicked() {
                        self.selected = Some(entry.path.clone());
                    }
                }
            });
        open
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn row(ui: &mut egui::Ui, entry: &Entry, selected: bool, active: bool) -> egui::Response {
    let (rect, hit) =
        ui.allocate_exact_size(vec2(ui.available_width(), 31.0), egui::Sense::click());
    hit.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            &entry.title,
        )
    });
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    if selected {
        painter.rect_filled(rect, 6.0, visuals.selection.bg_fill);
    } else if hit.hovered() {
        painter.rect_filled(rect, 6.0, visuals.widgets.hovered.weak_bg_fill);
    }
    if hit.has_focus() {
        painter.rect_stroke(
            rect,
            6.0,
            Stroke::new(1.0, visuals.hyperlink_color),
            egui::StrokeKind::Inside,
        );
    }
    if active {
        painter.rect_filled(
            Rect::from_min_size(
                pos2(rect.left() + 1.0, rect.top() + 6.0),
                vec2(3.0, rect.height() - 12.0),
            ),
            2.0,
            visuals.hyperlink_color,
        );
    }
    let color = workspace_style::file_color(&entry.path, ui);
    let icon = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(16.0, 15.0));
    let badge = if entry.directory {
        workspace_style::folder(&painter, icon, visuals.hyperlink_color);
        None
    } else {
        let sheet = icon.shrink2(vec2(2.0, 0.0));
        painter.rect_stroke(
            sheet,
            2.0,
            Stroke::new(1.0, color),
            egui::StrokeKind::Inside,
        );
        for dy in [5.0, 9.0] {
            let start = sheet.min + vec2(3.0, dy);
            painter.line_segment([start, start + vec2(5.0, 0.0)], Stroke::new(1.0, color));
        }
        entry
            .path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.chars().take(7).collect::<String>().to_uppercase())
    };
    let mut title_right = rect.right() - 8.0;
    if let Some(badge) = badge {
        let text = painter.layout_no_wrap(badge, FontId::monospace(10.0), color);
        let edge = rect.right() - 7.0;
        let badge_rect = Rect::from_center_size(
            pos2(edge - (text.size().x + 10.0) * 0.5, rect.center().y),
            vec2(text.size().x + 10.0, 19.0),
        );
        painter.rect_filled(badge_rect, 5.0, color.gamma_multiply(0.14));
        painter.galley(
            Align2::CENTER_CENTER
                .anchor_size(badge_rect.center(), text.size())
                .min,
            text,
            color,
        );
        title_right = badge_rect.left() - 7.0;
    }
    let title_left = rect.left() + 32.0;
    let title_color = if entry.directory || kind(&entry.path).is_some() {
        visuals.text_color()
    } else {
        visuals.weak_text_color()
    };
    let mut layout = egui::text::LayoutJob::simple(
        entry.title.clone(),
        FontId::proportional(13.0),
        title_color,
        (title_right - title_left).max(1.0),
    );
    layout.wrap.max_rows = 1;
    layout.wrap.break_anywhere = true;
    let title = painter.layout_job(layout);
    painter.galley(
        pos2(title_left, rect.center().y - title.size().y * 0.5),
        title,
        title_color,
    );
    hit.on_hover_text(entry.path.display().to_string())
}
