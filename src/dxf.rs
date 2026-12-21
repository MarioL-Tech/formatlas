use std::path::Path;

use eframe::egui;

use crate::{
    loaders::{self, DxfPreview, Job, LoadResult},
    picture::Picture,
};

/// Keep model navigation and pins intact. Hold at most one paper image,
/// with its own zoom and no model measurements or SVG export.
pub struct Drawing {
    model: Option<Picture>,
    sheets: Vec<String>,
    stamp: String,
    selected: Option<usize>,
    loading: Option<Job<egui::ColorImage>>,
    sheet: Option<LoadResult<Picture>>,
}

impl Drawing {
    pub fn new(ctx: &egui::Context, preview: DxfPreview, path: &Path) -> Self {
        let mut drawing = Self {
            model: preview
                .model
                .map(|(image, geometry)| Picture::dxf(ctx, image, geometry)),
            sheets: preview.sheets,
            stamp: preview.stamp,
            selected: None,
            loading: None,
            sheet: None,
        };
        if drawing.model.is_none() {
            drawing.select(ctx, path, Some(0));
        }
        drawing
    }

    fn select(&mut self, ctx: &egui::Context, path: &Path, index: Option<usize>) {
        self.selected = index;
        self.sheet = None;
        self.loading = index.map(|i| {
            let name = self.sheets[i].clone();
            let stamp = self.stamp.clone();
            let path = path.to_owned();
            Job::spawn(ctx, move || loaders::dxf_sheet(&path, &name, &stamp))
        });
    }

    pub fn can_export(&self) -> bool {
        self.selected.is_none() && self.model.as_ref().is_some_and(Picture::can_export)
    }

    pub fn request_export(&mut self, path: &Path) {
        if self.selected.is_none()
            && let Some(model) = &mut self.model
        {
            model.request_export(path);
        }
    }

    fn current(&mut self) -> Option<&mut Picture> {
        match self.selected {
            None => self.model.as_mut(),
            Some(_) => self.sheet.as_mut()?.as_mut().ok(),
        }
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui, path: &Path) {
        if let Some(result) = self.loading.as_ref().and_then(Job::poll) {
            self.loading = None;
            self.sheet = Some(
                result
                    .map(|image| Picture::new(ui.ctx(), image, "DXF · paper space".into(), false)),
            );
        }
        if !self.sheets.is_empty() {
            let mut selected = self.selected;
            let enabled =
                self.loading.is_none() && self.model.as_ref().is_none_or(Picture::can_export);
            ui.add_enabled_ui(enabled, |ui| {
                let label = selected.map_or("Model space", |i| self.sheets[i].as_str());
                egui::ComboBox::from_id_salt("dxf-layout")
                    .selected_text(label)
                    .width(132.0)
                    .truncate()
                    .show_ui(ui, |ui| {
                        if self.model.is_some() {
                            ui.selectable_value(&mut selected, None, "Model space");
                            ui.separator();
                        }
                        for (i, name) in self.sheets.iter().enumerate() {
                            ui.selectable_value(&mut selected, Some(i), name);
                        }
                    });
            });
            if selected != self.selected {
                self.select(ui.ctx(), path, selected);
            }
        }
        if let Some(picture) = self.current() {
            picture.toolbar(ui);
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, path: &Path) {
        if let Some(picture) = self.current() {
            picture.show(ui, path);
        } else if let Some(Err(message)) = &self.sheet {
            ui.colored_label(ui.visuals().error_fg_color, message);
        } else {
            ui.spinner();
            ui.label("Opening sheet…");
        }
    }
}
