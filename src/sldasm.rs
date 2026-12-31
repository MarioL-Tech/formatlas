//! SOLIDWORKS saved occurrence inventory and display mesh. No link resolution or mates.
mod container;
mod graphics;
mod inventory;
mod parts;
mod tree;

pub(crate) use graphics::part::open as open_part;
pub(crate) use inventory::{Inventory, Occurrences};

use std::{collections::HashSet, path::Path, sync::Arc};

use eframe::egui::{self, RichText};

use crate::{
    cad_renderer::CadMesh,
    component_tree,
    export::{Export, ExportTarget},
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
    loaders::embedded_image(bytes, image::ImageFormat::Png, 2048)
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
    export: Export,
    tree: tree::Tree,
    picture: Option<Picture>,
    selected: Option<usize>,
    scroll_to_selection: bool,
    browse: Browse,
    mesh: Option<SavedMesh>,
}

struct Matches<T> {
    query: String,
    filter: tree::Filter,
    rows: T,
}

impl<T> Matches<T> {
    fn cached<'a>(
        slot: &'a mut Option<Self>,
        query: &str,
        filter: tree::Filter,
        search: impl FnOnce() -> T,
    ) -> &'a T {
        if slot
            .as_ref()
            .is_some_and(|m| m.query != query || m.filter != filter)
        {
            *slot = None;
        }
        &slot
            .get_or_insert_with(|| Self {
                query: query.to_owned(),
                filter,
                rows: search(),
            })
            .rows
    }
}

#[derive(Default)]
struct Browse {
    parts: bool,
    part_query: String,
    query: String,
    filter: tree::Filter,
    collapsed: HashSet<usize>,
    // Each browser belongs to one immutable saved inventory.
    folded: Option<Arc<[usize]>>,
    filtered: Option<Matches<component_tree::SearchRows>>,
    part_hits: Option<Matches<Vec<(usize, usize)>>>,
}

impl Browse {
    fn matching_parts(&mut self, tree: &tree::Tree) -> &[(usize, usize)] {
        Matches::cached(
            &mut self.part_hits,
            &self.part_query,
            tree::Filter::All,
            || tree.matching_parts(&self.part_query),
        )
        .as_slice()
    }

    fn select_parts(&mut self, tree: &tree::Tree, selected: Option<usize>) -> Option<usize> {
        let i = selected.filter(|&i| !tree.rows[i].assembly)?;
        if !self.part_query.is_empty()
            && !self
                .matching_parts(tree)
                .iter()
                .any(|&(group, _)| tree.parts[group].copies.binary_search(&i).is_ok())
        {
            self.part_query.clear();
        }
        Some(i)
    }

    fn show_group(&mut self, group: usize) {
        self.query = format!("part#{}", group + 1);
        self.filter = tree::Filter::All;
    }

    fn filtering(&self) -> bool {
        self.filter != tree::Filter::All || !self.query.trim().is_empty()
    }

    fn search(&mut self, tree: &tree::Tree) -> &component_tree::SearchRows {
        Matches::cached(&mut self.filtered, &self.query, self.filter, || {
            tree.matching_rows(&self.query, self.filter)
        })
    }

    fn indices(&mut self, tree: &tree::Tree) -> Arc<[usize]> {
        // Search temporarily opens the matching paths without changing
        // the branch choices for the unfiltered tree.
        if self.filtering() {
            self.search(tree).visible.clone()
        } else {
            self.folded
                .get_or_insert_with(|| {
                    component_tree::visible_rows(tree.rows.iter().map(|r| r.depth), &self.collapsed)
                        .into()
                })
                .clone()
        }
    }

    fn reveal(&mut self, tree: &tree::Tree, i: usize) {
        self.parts = false;
        if self.filtering() && self.search(tree).visible.binary_search(&i).is_err() {
            self.query.clear();
            self.filter = tree::Filter::All;
        }
        if !self.filtering() {
            let before = self.collapsed.len();
            component_tree::reveal(i, |j| tree.rows[j].depth, &mut self.collapsed);
            if self.collapsed.len() != before {
                self.folded = None;
            }
        }
    }
}

struct SavedMesh {
    model: Model,
    states: DisplayStates,
    showing: bool,
}

fn state_label(name: &str, mask: &[bool], rows: &[tree::Row], selected: Option<usize>) -> String {
    let visible = |parts: &[bool]| parts.iter().filter(|&&shown| shown).count();
    let label = format!("{name}\n{}/{} visible", visible(mask), mask.len());
    let Some(i) = selected else {
        return label;
    };
    // The mask follows expanded leaf order, not row numbers, Parts groups
    // or the order of the saved display-state columns.
    let first = rows[..i].iter().filter(|row| !row.assembly).count();
    let number = i + 1;
    if rows[i].assembly {
        let total = rows[i].references.total;
        let shown = visible(&mask[first..first + total]);
        format!("{label} · Row #{number}: {shown}/{total} visible")
    } else {
        let status = if mask[first] { "shown" } else { "hidden" };
        format!("{label} · Row #{number} {status}")
    }
}

impl SavedMesh {
    // Both decoders preserve the inventory's depth-first occurrence order.
    // Only the 3D tree includes the document root.
    fn enter_structure(&mut self, tree: &tree::Tree, browse: &mut Browse) -> Option<usize> {
        self.showing = false;
        browse.parts = false;
        let i = self.model.selected_component()?.checked_sub(1)?;
        browse.reveal(tree, i);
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
            export: Export::default(),
            tree: self.tree,
            picture: self
                .image
                .map(|image| Picture::new(ctx, image, "Embedded image · Not 3D".into(), false)),
            selected: None,
            scroll_to_selection: false,
            browse: Browse::default(),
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
    pub fn can_export_tree(&self) -> bool {
        !self.tree.rows.is_empty() && self.export.available()
    }

    pub fn request_tree_export(&mut self, path: &Path) {
        if self.can_export_tree() {
            self.export.request(
                path,
                ExportTarget::SavedTree(Occurrences::snapshot(&self.tree)),
            );
        }
    }

    pub fn can_export(&self) -> bool {
        !self.tree.parts.is_empty() && self.export.available()
    }

    pub fn request_export(&mut self, path: &Path) {
        if self.can_export() {
            self.export.request(
                path,
                ExportTarget::SavedParts(Inventory::snapshot(&self.tree)),
            );
        }
    }

    pub fn show_export(&mut self, ui: &mut egui::Ui, path: &Path) {
        self.export.show_dialog(ui, path);
        self.export.feedback(ui);
    }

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
                self.selected = mesh.enter_structure(&self.tree, &mut self.browse);
                self.scroll_to_selection = self.selected.is_some();
            }
            ui.menu_button("3D mesh", |ui| {
                ui.weak("Saved display states");
                egui::ScrollArea::vertical()
                    .max_height(280.0)
                    .show(ui, |ui| {
                        for (state, (name, mask)) in mesh.states.iter().enumerate() {
                            let label = state_label(name, mask, &self.tree.rows, self.selected);
                            if ui.button(label).clicked() {
                                mesh.choose_state(state, &mut self.selected);
                                ui.close();
                                break;
                            }
                        }
                    });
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
                    self.scroll_to_selection =
                        components(ui, &self.tree, &mut self.selected, &mut self.browse, reveal);
                });
            picture.show(ui, path);
        } else {
            self.scroll_to_selection =
                components(ui, &self.tree, &mut self.selected, &mut self.browse, reveal);
        }
    }
}

fn components(
    ui: &mut egui::Ui,
    tree: &tree::Tree,
    selected: &mut Option<usize>,
    browse: &mut Browse,
    mut reveal: bool,
) -> bool {
    let rows = &tree.rows;
    ui.horizontal_wrapped(|ui| {
        if ui
            .selectable_value(&mut browse.parts, false, format!("Tree · {}", rows.len()))
            .changed()
            && let Some(i) = *selected
        {
            browse.reveal(tree, i);
            reveal = true;
        }
        if !tree.parts.is_empty()
            && ui
                .selectable_value(
                    &mut browse.parts,
                    true,
                    format!("Parts · {}", tree.parts.len()),
                )
                .on_hover_text("Group part references by saved model and configuration.")
                .changed()
        {
            *selected = browse.select_parts(tree, *selected);
            reveal = selected.is_some();
        }
    });
    ui.add(egui::Label::new(format!("Configuration: {}", tree.configuration)).truncate());
    if tree.stale {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "Saved configuration needs an update.",
        );
    }
    if browse.parts {
        if let Some(i) = parts::show(ui, tree, selected, browse, reveal) {
            browse.reveal(tree, i);
            return true;
        }
        return false;
    }
    ui.weak("References only. Linked files were not opened.");
    ui.separator();
    if ui
        .add(
            egui::TextEdit::singleline(&mut browse.query)
                .hint_text("Name, file, #row or part#3")
                .char_limit(256)
                .desired_width(f32::INFINITY),
        )
        .on_hover_text("Use #12 for saved tree row 12 or part#3 for all copies of Parts group 3.")
        .changed()
    {
        *selected = None;
    }
    if rows.iter().any(|r| r.hidden || r.suppressed) {
        ui.horizontal_wrapped(|ui| {
            use tree::Filter;
            for (filter, name) in [
                (Filter::All, "All"),
                (Filter::Hidden, "Hidden"),
                (Filter::Suppressed, "Suppressed"),
            ] {
                let count = rows.iter().filter(|row| filter.matches(row)).count();
                if count > 0 && ui.selectable_value(&mut browse.filter, filter, format!("{name} {count}"))
                    .on_hover_text("Saved reference flags, including inherited flags. Not display-state visibility.")
                    .changed()
                {
                    *selected = None;
                }
            }
        });
    }
    if browse.filtering()
        && let Some(i) = browse.search(tree).navigation(ui, *selected)
    {
        *selected = Some(i);
        reveal = true;
    }
    if let Some(i) = *selected {
        let row = &rows[i];
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .small_button("×")
                    .on_hover_text("Clear selection")
                    .clicked()
                {
                    *selected = None;
                }
                ui.strong(if row.assembly { "Subassembly" } else { "Part" });
                ui.weak(format!("Row #{}", i + 1));
                if let Some(parent) = row.parent
                    && ui
                        .small_button("Parent")
                        .on_hover_text(format!("Select {}", rows[parent].name))
                        .clicked()
                {
                    *selected = Some(parent);
                    browse.reveal(tree, parent);
                    reveal = true;
                }
            });
            ui.add(egui::Label::new(&row.name).truncate())
                .on_hover_text(tree.instance_path(i));
            if row.assembly {
                let counts = row.references;
                ui.label(format!("Saved part references: {}", counts.total))
                    .on_hover_text(
                        "Entire branch, including folded and filtered copies. Not a BOM.",
                    );
                reference_counts(ui, counts);
            }
            ui.add(egui::Label::new(&row.file).truncate())
                .on_hover_text(&row.file);
            ui.add(egui::Label::new(format!("Configuration: {}", row.configuration)).truncate());
            let flags = reference_flags(rows, i);
            if !flags.is_empty() {
                ui.weak(flags);
            }
        });
    }
    let indices = browse.indices(tree);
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
    let folding = !browse.filtering() && rows.iter().any(|r| r.depth > 0);
    scroll.show_rows(ui, height, indices.len(), |ui, range| {
        for &i in &indices[range] {
            let row = &rows[i];
            let text = instance_label(row, &row.name);
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(row.depth as f32 * 14.0);
                    if folding {
                        if rows.get(i + 1).is_some_and(|next| next.depth > row.depth) {
                            if component_tree::toggle(ui, i, &mut browse.collapsed) {
                                browse.folded = None;
                            }
                        } else {
                            ui.add_space(22.0 + ui.spacing().item_spacing.x);
                        }
                    }
                    if ui
                        .add(egui::Button::selectable(*selected == Some(i), text))
                        .on_hover_text(format!("{}\n{}", row.name, row.file))
                        .clicked()
                    {
                        *selected = Some(i);
                    }
                })
            });
        }
    });
    false
}

fn reference_counts(ui: &mut egui::Ui, counts: tree::References) {
    if counts.hidden > 0 || counts.suppressed > 0 {
        ui.weak(format!(
            "Hidden: {} · Suppressed: {}\nBoth: {} · Neither: {}",
            counts.hidden, counts.suppressed, counts.both, counts.neither()
        ))
        .on_hover_text(
            "Includes inherited flags. Copies with both flags count toward both totals. These flags do not determine 3D visibility.",
        );
    }
}

fn reference_flags(rows: &[tree::Row], index: usize) -> String {
    let row = &rows[index];
    let (hidden, suppressed) = tree::flag_sources(rows, index);
    let mut flags = Vec::new();
    for (source, label) in [(hidden, "Hidden"), (suppressed, "Suppressed")] {
        if let Some(i) = source {
            flags.push(if i == index {
                label.to_owned()
            } else {
                format!("{label} by row #{}", i + 1)
            });
        }
    }
    for (active, label) in [
        (row.excluded, "Excluded from BOM"),
        (row.virtual_part, "Virtual"),
        (row.flexible, "Flexible"),
    ] {
        if active {
            flags.push(label.to_owned());
        }
    }
    flags.join(" · ")
}

fn instance_label(row: &tree::Row, name: &str) -> RichText {
    let mut text = RichText::new(name);
    if row.assembly {
        text = text.strong();
    }
    if row.hidden {
        text = text.weak();
    }
    if row.suppressed {
        text = text.strikethrough();
    }
    text
}
