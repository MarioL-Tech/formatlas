//! SOLIDWORKS saved occurrence inventory. No link resolution, geometry or mates.
mod container;
mod tree;

use std::{io::Cursor, path::Path};

use eframe::egui::{self, RichText};

use crate::{
    loaders::{self, LoadResult},
    picture::Picture,
};

pub struct Saved {
    tree: tree::Tree,
    image: Option<egui::ColorImage>,
}

fn preview(bytes: &[u8]) -> Option<egui::ColorImage> {
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?.into_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    ))
}

pub fn open(path: &Path) -> LoadResult<Saved> {
    let bytes = loaders::read_bounded(path, 128 * 1024 * 1024)?;
    let members = container::read(&bytes).ok_or(
        "Could not read the saved SOLIDWORKS assembly structure. Export STEP for 3D viewing.",
    )?;
    Ok(Saved {
        tree: tree::parse(&members.xml)?,
        image: members.png.as_deref().and_then(preview),
    })
}

pub struct Assembly {
    tree: tree::Tree,
    picture: Option<Picture>,
    selected: Option<usize>,
    query: String,
}

impl Saved {
    pub fn view(self, ctx: &egui::Context) -> Assembly {
        Assembly {
            tree: self.tree,
            picture: self
                .image
                .map(|image| Picture::new(ctx, image, "Embedded image · Not 3D".into(), false)),
            selected: None,
            query: String::new(),
        }
    }
}

impl Assembly {
    pub fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.strong("SOLIDWORKS · Saved assembly");
        if let Some(picture) = &mut self.picture {
            picture.toolbar(ui);
        } else {
            ui.weak("Structure only · No 3D geometry");
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, path: &Path) {
        if let Some(picture) = &mut self.picture {
            let width = ui.available_width();
            egui::SidePanel::right(ui.id().with("saved-assembly"))
                .default_width(310.0)
                .width_range(180.0..=(width * 0.6).clamp(180.0, 600.0))
                .show_inside(ui, |ui| {
                    components(ui, &self.tree, &mut self.selected, &mut self.query)
                });
            picture.show(ui, path);
        } else {
            components(ui, &self.tree, &mut self.selected, &mut self.query);
        }
    }
}

fn components(
    ui: &mut egui::Ui,
    tree: &tree::Tree,
    selected: &mut Option<usize>,
    query: &mut String,
) {
    let rows = &tree.rows;
    ui.strong(format!("Components · {}", rows.len()));
    ui.add(egui::Label::new(format!("Configuration: {}", tree.configuration)).truncate());
    if tree.stale {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "Saved configuration needs an update.",
        );
    }
    ui.weak("References only. Linked files were not opened.");
    ui.separator();
    if ui
        .add(
            egui::TextEdit::singleline(query)
                .hint_text("Filter components")
                .char_limit(256)
                .desired_width(f32::INFINITY),
        )
        .changed()
    {
        *selected = None;
    }
    if let Some(i) = *selected {
        let row = &rows[i];
        ui.group(|ui| {
            ui.horizontal(|ui| {
                if ui
                    .small_button("×")
                    .on_hover_text("Clear selection")
                    .clicked()
                {
                    *selected = None;
                }
                ui.strong(if row.assembly { "Subassembly" } else { "Part" });
            });
            ui.add(egui::Label::new(&row.file).truncate())
                .on_hover_text(&row.file);
            ui.add(egui::Label::new(format!("Configuration: {}", row.configuration)).truncate());
            let mut flags = Vec::new();
            for (active, label) in [
                (row.hidden, "Hidden"),
                (row.suppressed, "Suppressed"),
                (row.excluded, "Excluded from BOM"),
                (row.virtual_part, "Virtual"),
                (row.flexible, "Flexible"),
            ] {
                if active {
                    flags.push(label);
                }
            }
            if !flags.is_empty() {
                ui.weak(flags.join(" · "));
            }
        });
    }
    let indices = tree.matching_rows(query);
    if indices.is_empty() {
        ui.weak("No matching components");
    }
    let height = ui.spacing().interact_size.y;
    egui::ScrollArea::both().show_rows(ui, height, indices.len(), |ui, range| {
        for &i in &indices[range] {
            let row = &rows[i];
            let mut text = RichText::new(&row.name);
            if row.assembly {
                text = text.strong();
            }
            if row.hidden {
                text = text.weak();
            }
            if row.suppressed {
                text = text.strikethrough();
            }
            ui.horizontal(|ui| {
                ui.add_space(row.depth as f32 * 14.0);
                if ui
                    .add(egui::Button::selectable(*selected == Some(i), text))
                    .on_hover_text(format!("{}\n{}", row.name, row.file))
                    .clicked()
                {
                    *selected = Some(i);
                }
            });
        }
    });
}
