//! SOLIDWORKS saved occurrence inventory and display mesh. No link resolution or mates.
mod container;
mod graphics;
mod tree;

pub(crate) use graphics::part::open as open_part;

use std::{io::Cursor, path::Path};

use eframe::egui::{self, RichText};

use crate::{
    cad_renderer::CadMesh,
    loaders::{self, LoadResult},
    model::Model,
    picture::Picture,
    step::Geometry,
};

type DisplayStates = Vec<(String, Vec<bool>)>;

pub struct Saved {
    tree: tree::Tree,
    image: Option<egui::ColorImage>,
    mesh: Option<(Geometry, DisplayStates)>,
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
    let mut tree = tree::parse(&members.xml)?;
    let mesh = members.display.as_deref().and_then(|bytes| {
        if tree.split.is_some() {
            graphics::split::decode(bytes, &tree, members.split.as_ref()?)
        } else if let Some(layout) = &tree.inline {
            graphics::inline::decode(bytes, &tree, layout, members.stamps.as_ref()?)
        } else {
            graphics::decode(bytes, &tree)
        }
    });
    tree.graphics = None;
    tree.inline = None;
    tree.split = None;
    Ok(Saved {
        tree,
        image: members.png.as_deref().and_then(preview),
        mesh,
    })
}

pub struct Assembly {
    tree: tree::Tree,
    picture: Option<Picture>,
    selected: Option<usize>,
    scroll_to_selection: bool,
    query: String,
    mesh: Option<SavedMesh>,
}

struct SavedMesh {
    model: Model,
    states: DisplayStates,
    showing: bool,
}

impl SavedMesh {
    // Both decoders preserve the inventory's depth-first occurrence order.
    // Only the 3D tree includes the document root.
    fn enter_structure(&mut self, tree: &tree::Tree, query: &mut String) -> Option<usize> {
        self.showing = false;
        let i = self.model.selected_component()?.checked_sub(1)?;
        if !query.is_empty() && !tree.matching_rows(query).contains(&i) {
            query.clear();
        }
        Some(i)
    }

    fn choose_state(&mut self, state: usize, selected: &mut Option<usize>) {
        // Transfer a Structure selection once. Switching between saved
        // states in 3D still resets manual selections.
        let selection = selected.take().map(|i| i + 1);
        self.model
            .apply_saved_visibility(&self.states[state].1, selection);
        self.showing = true;
    }
}

impl Saved {
    pub fn view(self, ctx: &egui::Context, renderer_available: bool) -> Assembly {
        Assembly {
            tree: self.tree,
            picture: self
                .image
                .map(|image| Picture::new(ctx, image, "Embedded image · Not 3D".into(), false)),
            selected: None,
            scroll_to_selection: false,
            query: String::new(),
            mesh: self
                .mesh
                .filter(|_| renderer_available)
                .map(|(geometry, states)| {
                    let mut model = Model::new(CadMesh::Step(geometry), "SOLIDWORKS · Saved mesh");
                    // A single saved state needs no choice. With multiple
                    // states, stay in Structure until one is selected.
                    if let [(_, mask)] = states.as_slice() {
                        model.apply_saved_visibility(mask, None);
                    }
                    SavedMesh {
                        model,
                        showing: states.len() == 1,
                        states,
                    }
                }),
        }
    }
}

impl Assembly {
    pub fn model(&self) -> Option<&Model> {
        self.mesh
            .as_ref()
            .filter(|mesh| mesh.showing)
            .map(|mesh| &mesh.model)
    }

    pub fn model_mut(&mut self) -> Option<&mut Model> {
        self.mesh
            .as_mut()
            .filter(|mesh| mesh.showing)
            .map(|mesh| &mut mesh.model)
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui) {
        if let Some(mesh) = &mut self.mesh {
            if mesh.showing
                && ui
                    .add_enabled(
                        !mesh.model.component_pick_pending(),
                        egui::Button::new("Structure"),
                    )
                    .clicked()
            {
                self.selected = mesh.enter_structure(&self.tree, &mut self.query);
                self.scroll_to_selection = self.selected.is_some();
            }
            ui.menu_button("3D mesh", |ui| {
                ui.weak("Saved display states");
                for (state, (name, _)) in mesh.states.iter().enumerate() {
                    if ui.button(name.as_str()).clicked() {
                        mesh.choose_state(state, &mut self.selected);
                        ui.close();
                        break;
                    }
                }
            });
            if mesh.showing {
                mesh.model.toolbar(ui);
                return;
            }
        }
        ui.strong("SOLIDWORKS · Saved assembly");
        if let Some(picture) = &mut self.picture {
            picture.toolbar(ui);
        } else {
            ui.weak("Structure only");
        }
    }

    pub fn show_structure(&mut self, ui: &mut egui::Ui, path: &Path) {
        let reveal = std::mem::take(&mut self.scroll_to_selection);
        if let Some(picture) = &mut self.picture {
            let width = ui.available_width();
            egui::SidePanel::right(ui.id().with("saved-assembly"))
                .default_width(310.0)
                .width_range(180.0..=(width * 0.6).clamp(180.0, 600.0))
                .show_inside(ui, |ui| {
                    components(ui, &self.tree, &mut self.selected, &mut self.query, reveal)
                });
            picture.show(ui, path);
        } else {
            components(ui, &self.tree, &mut self.selected, &mut self.query, reveal);
        }
    }
}

fn components(
    ui: &mut egui::Ui,
    tree: &tree::Tree,
    selected: &mut Option<usize>,
    query: &mut String,
    reveal: bool,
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
    let mut scroll = egui::ScrollArea::both();
    if reveal && let Some(i) = *selected {
        let row = indices.partition_point(|&index| index < i);
        let y = row as f32 * (height + ui.spacing().item_spacing.y);
        scroll = scroll.scroll_offset(egui::vec2(
            rows[i].depth as f32 * 14.0,
            (y - ui.available_height() * 0.5).max(0.0),
        ));
    }
    scroll.show_rows(ui, height, indices.len(), |ui, range| {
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
