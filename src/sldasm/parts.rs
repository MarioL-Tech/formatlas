//! Counts of saved part references, not a resolved bill of materials.

use super::tree::{Part, Tree};
use eframe::egui;

enum Jump {
    Copy,
    Group,
}

fn details(
    ui: &mut egui::Ui,
    tree: &Tree,
    part: &Part,
    index: usize,
) -> (Option<usize>, Option<Jump>) {
    let mut selected = Some(part.copies[index]);
    let mut jump = None;
    ui.group(|ui| {
        let count = part.copies.len();
        ui.horizontal_wrapped(|ui| {
            if ui
                .small_button("×")
                .on_hover_text("Clear selection")
                .clicked()
            {
                selected = None;
            }
            if count > 1 {
                if ui
                    .small_button("◀")
                    .on_hover_text("Previous copy")
                    .clicked()
                {
                    selected = Some(part.copies[(index + count - 1) % count]);
                }
                ui.strong(format!("{} of {count}", index + 1));
                if ui.small_button("▶").on_hover_text("Next copy").clicked() {
                    selected = Some(part.copies[(index + 1) % count]);
                }
            }
            if ui.small_button("Show in tree").clicked() {
                jump = Some(Jump::Copy);
            }
            if count > 1 && ui.small_button("Find all copies")
                .on_hover_text("Search the saved tree for this group, including hidden and suppressed copies.")
                .clicked() {
                jump = Some(Jump::Group);
            }
        });
        let i = part.copies[index];
        let row = &tree.rows[i];
        let path = tree.instance_path(i);
        ui.add(egui::Label::new(super::instance_label(row, &path)).truncate())
            .on_hover_text(&path);
        ui.add(egui::Label::new(&row.file).truncate())
            .on_hover_text(&row.file);
        ui.add(egui::Label::new(format!("Configuration: {}", row.configuration)).truncate())
            .on_hover_text(&row.configuration);
        if part.suppressed > 0 {
            ui.weak(format!("{} of {count} suppressed", part.suppressed));
        }
    });
    (selected, jump)
}

pub(super) fn show(
    ui: &mut egui::Ui,
    tree: &Tree,
    selected: &mut Option<usize>,
    browse: &mut super::Browse,
    reveal: bool,
) -> Option<usize> {
    let count: usize = tree.parts.iter().map(|p| p.copies.len()).sum();
    ui.weak(format!("{count} saved part references · Not a BOM"))
        .on_hover_text(
            "Includes hidden, suppressed and excluded references. Linked files were not opened.",
        );
    ui.separator();
    let changed = ui
        .add(
            egui::TextEdit::singleline(&mut browse.part_query)
                .id_salt("part-search")
                .hint_text("Part, instance, config or #group")
                .char_limit(256)
                .desired_width(f32::INFINITY),
        )
        .on_hover_text("Use #3 for group 3 of this assembly’s saved Parts CSV.")
        .changed();
    if changed {
        *selected = None;
    }
    let hits = browse.matching_parts(tree);
    if hits.is_empty() {
        ui.weak("No matching parts");
        return None;
    }
    let current = selected.and_then(|i| {
        hits.iter().enumerate().find_map(|(pos, &(group, _))| {
            tree.parts[group]
                .copies
                .binary_search(&i)
                .ok()
                .map(|index| (pos, index))
        })
    });
    let height = ui.spacing().interact_size.y;
    let mut scroll = egui::ScrollArea::vertical().id_salt("parts");
    if let Some((pos, index)) = current {
        let group = hits[pos].0;
        let part = &tree.parts[group];
        let (copy, jump) = details(ui, tree, part, index);
        *selected = copy;
        if let Some(jump) = jump {
            if matches!(jump, Jump::Group) {
                browse.show_group(group);
            }
            return copy;
        }
        if reveal {
            let y = pos as f32 * (height + ui.spacing().item_spacing.y);
            scroll = scroll.vertical_scroll_offset((y - ui.available_height() * 0.5).max(0.0));
        }
    } else if changed {
        scroll = scroll.vertical_scroll_offset(0.0);
    }
    scroll.show_rows(ui, height, hits.len(), |ui, range| {
        for pos in range {
            let (group, focus) = hits[pos];
            let part = &tree.parts[group];
            let row = &tree.rows[focus];
            let label = format!(
                "#{}  ·  {} ×  {}  ·  {}",
                group + 1,
                part.copies.len(),
                row.file,
                row.configuration
            );
            let active = current.is_some_and(|(selected, _)| pos == selected);
            let response = ui
                .push_id(group, |ui| {
                    ui.add(egui::Button::selectable(active, label.as_str()).truncate())
                        .on_hover_text(label.as_str())
                })
                .inner;
            if response.clicked() {
                *selected = Some(focus);
            }
        }
    });
    None
}
